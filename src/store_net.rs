//! Вишлист и бесплатные игры Epic через публичные endpoint'ы
//! без ключей и аккаунтов (этап 3, пункты 9–10).
//!
//! - Цены Steam: store `appdetails` (тот же публичный API, что
//!   отдаёт арт) — `price_overview` с финальной/начальной ценой
//!   и процентом скидки в валюте региона запроса.
//! - Новости игры: `ISteamNews/GetNewsForApp` без ключа.
//! - Epic: публичный `freeGamesPromotions` магазина Epic.
//!
//! Честно офлайн: вызывающий код кэширует результат с датой в
//! профиле и при ошибке сети показывает кэш с датой, а не
//! выдуманные цены. Никаких куков и чужих ключей.

use crate::model::{now_unix, EpicFreeGame, WishlistItem};

/// Разобрать цену из appdetails одного appid. `None` — Steam не
/// отдал данные (игра снята с продажи / регион).
pub fn parse_wishlist_price(json: &serde_json::Value, appid: u32) -> Option<WishlistItem> {
    let entry = &json[appid.to_string()];
    if entry["success"].as_bool() != Some(true) {
        return None;
    }
    let data = &entry["data"];
    let title = data["name"].as_str()?.to_string();
    let price = &data["price_overview"];
    let is_free = data["is_free"].as_bool().unwrap_or(false);
    Some(WishlistItem {
        appid,
        title,
        price_final: if is_free {
            Some("Free".into())
        } else {
            price["final_formatted"].as_str().map(str::to_string)
        },
        price_initial: price["initial_formatted"].as_str().map(str::to_string),
        discount_percent: price["discount_percent"].as_u64().unwrap_or(0) as u32,
        news_title: None,
        fetched_unix: Some(now_unix()),
    })
}

/// Заголовок свежей новости из ISteamNews/GetNewsForApp.
pub fn parse_news_title(json: &serde_json::Value) -> Option<String> {
    json["appnews"]["newsitems"].as_array()?.first()?["title"]
        .as_str()
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
}

fn get_json(url: &str) -> Result<serde_json::Value, String> {
    let agent = crate::net::agent();
    let mut resp = agent.get(url).call().map_err(|e| format!("сеть: {e}"))?;
    let text = resp
        .body_mut()
        .with_config()
        .limit(4 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| format!("сеть: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("ответ магазина: {e}"))
}

/// Обновить один элемент вишлиста (цена + новость). Блокирующий
/// вызов — только из фоновой задачи.
pub fn fetch_wishlist_item(appid: u32) -> Result<WishlistItem, String> {
    let url = format!(
        "https://store.steampowered.com/api/appdetails?appids={appid}&filters=basic,price_overview&l=russian"
    );
    let json = get_json(&url)?;
    let mut item = parse_wishlist_price(&json, appid)
        .ok_or_else(|| "Steam не отдал данные этой игры".to_string())?;
    // Новость — best effort: её отсутствие не ломает цену.
    let news_url = format!(
        "https://api.steampowered.com/ISteamNews/GetNewsForApp/v2/?appid={appid}&count=1&maxlength=0"
    );
    if let Ok(news) = get_json(&news_url) {
        item.news_title = parse_news_title(&news);
    }
    Ok(item)
}

/// ISO-8601 `2026-12-31T16:00:00.000Z` -> unix (UTC). Только
/// формат Epic/Steam; мусор честно даёт None.
pub fn parse_iso8601_unix(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() < 19 {
        return None;
    }
    let num = |from: usize, len: usize| -> Option<i64> { text.get(from..from + len)?.parse().ok() };
    let year = num(0, 4)?;
    let month = num(5, 2)?;
    let day = num(8, 2)?;
    let hour = num(11, 2)?;
    let minute = num(14, 2)?;
    let second = num(17, 2)?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // days-from-civil (Howard Hinnant).
    let y_adj = if month <= 2 { year - 1 } else { year };
    let era = y_adj.div_euclid(400);
    let yoe = y_adj.rem_euclid(400);
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second)
}

/// Разобрать freeGamesPromotions Epic: только игры, бесплатные
/// прямо сейчас (promotionalOffers с discountPercentage == 0,
/// то есть цена снижена до нуля), а не «скоро бесплатно».
pub fn parse_epic_free(json: &serde_json::Value) -> Vec<EpicFreeGame> {
    let mut out = Vec::new();
    let Some(elements) = json["data"]["Catalog"]["searchStore"]["elements"].as_array() else {
        return out;
    };
    for element in elements {
        let Some(title) = element["title"].as_str() else {
            continue;
        };
        let offers = &element["promotions"]["promotionalOffers"];
        let Some(groups) = offers.as_array() else {
            continue;
        };
        let mut ends = None;
        let mut is_free_now = false;
        for group in groups {
            if let Some(list) = group["promotionalOffers"].as_array() {
                for offer in list {
                    let pct = offer["discountSetting"]["discountPercentage"]
                        .as_u64()
                        .unwrap_or(100);
                    if pct == 0 {
                        is_free_now = true;
                        ends = offer["endDate"]
                            .as_str()
                            .and_then(parse_iso8601_unix)
                            .or(ends);
                    }
                }
            }
        }
        if !is_free_now {
            continue;
        }
        // Ссылка на страницу магазина из mappings/productSlug.
        let slug = element["catalogNs"]["mappings"]
            .as_array()
            .and_then(|m| m.first())
            .and_then(|m| m["pageSlug"].as_str())
            .or_else(|| element["productSlug"].as_str());
        out.push(EpicFreeGame {
            title: title.to_string(),
            ends_unix: ends,
            url: slug.map(|s| format!("https://store.epicgames.com/p/{s}")),
        });
    }
    out
}

/// Скачать список бесплатных игр Epic (публичный endpoint
/// магазина, без аккаунта). Блокирующий — фоновая задача.
pub fn fetch_epic_free() -> Result<Vec<EpicFreeGame>, String> {
    let url = "https://store-site-backend-static.ak.epicgames.com/freeGamesPromotions?locale=ru-RU&country=RU&allowCountries=RU";
    let json = get_json(url)?;
    Ok(parse_epic_free(&json))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wishlist_price_parse_discount_and_free() {
        let json: serde_json::Value = serde_json::json!({
            "570": {"success": true, "data": {
                "name": "Dota 2", "is_free": true
            }},
            "730": {"success": true, "data": {
                "name": "Game", "is_free": false,
                "price_overview": {
                    "final_formatted": "499 ₽",
                    "initial_formatted": "999 ₽",
                    "discount_percent": 50
                }
            }},
            "1": {"success": false}
        });
        let free = parse_wishlist_price(&json, 570).unwrap();
        assert_eq!(free.price_final.as_deref(), Some("Free"));
        let sale = parse_wishlist_price(&json, 730).unwrap();
        assert_eq!(sale.discount_percent, 50);
        assert_eq!(sale.price_final.as_deref(), Some("499 ₽"));
        assert!(parse_wishlist_price(&json, 1).is_none());
        assert!(parse_wishlist_price(&json, 999).is_none());
    }

    #[test]
    fn news_and_iso_parse() {
        let json: serde_json::Value = serde_json::json!({
            "appnews": {"newsitems": [{"title": "Обновление 2.0"}]}
        });
        assert_eq!(parse_news_title(&json).as_deref(), Some("Обновление 2.0"));
        assert_eq!(parse_news_title(&serde_json::json!({})), None);
        // 2026-01-01T00:00:00Z
        assert_eq!(
            parse_iso8601_unix("2026-01-01T00:00:00.000Z"),
            Some(1_767_225_600)
        );
        assert_eq!(parse_iso8601_unix("мусор"), None);
    }

    #[test]
    fn epic_free_only_current_zero_discount() {
        let json: serde_json::Value = serde_json::json!({
            "data": {"Catalog": {"searchStore": {"elements": [
                {
                    "title": "Free Now",
                    "productSlug": "free-now",
                    "promotions": {"promotionalOffers": [
                        {"promotionalOffers": [{
                            "endDate": "2026-01-08T16:00:00.000Z",
                            "discountSetting": {"discountPercentage": 0}
                        }]}
                    ], "upcomingPromotionalOffers": []}
                },
                {
                    "title": "Sale Only",
                    "promotions": {"promotionalOffers": [
                        {"promotionalOffers": [{
                            "endDate": "2026-01-08T16:00:00.000Z",
                            "discountSetting": {"discountPercentage": 50}
                        }]}
                    ]}
                },
                {"title": "No Promo", "promotions": null}
            ]}}}
        });
        let free = parse_epic_free(&json);
        assert_eq!(free.len(), 1);
        assert_eq!(free[0].title, "Free Now");
        assert!(free[0].ends_unix.is_some());
        assert_eq!(
            free[0].url.as_deref(),
            Some("https://store.epicgames.com/p/free-now")
        );
        assert!(parse_epic_free(&serde_json::json!({})).is_empty());
    }
}
