//! Проверка обновлений PlayDeck через публичный GitHub Releases API
//! репозитория boyyhbm/PlayDeck (без токена).
//!
//! Схема релизов: workflow на каждый пуш в `main` публикует релиз
//! с тегом `v<run_number>` — номер запуска GitHub Actions, НЕ
//! семвер, — и ассетом `playdeck.exe`. Поэтому «новее ли релиз»
//! определяется не сравнением версий, а номером сборки:
//!
//! - exe из CI знает свой номер (`GITHUB_RUN_NUMBER`, встраивает
//!   build.rs) — обновление есть, если номер тега больше;
//! - локальная сборка номера не имеет — сравниваем дату
//!   публикации релиза с датой сборки exe;
//! - ручной семверный релиз (`v0.7.0`) по-прежнему сравнивается
//!   с версией приложения.
//!
//! Ошибки классифицируются честно: «релизов ещё нет» (404),
//! rate limit (403/429), таймаут, сеть/DNS и битый ответ — это
//! разные сообщения пользователю, а не одно «нет сети или
//! GitHub». Детали каждой ошибки пишутся в лог вызывающим.

use crate::install::parse_version;

pub const REPO: &str = "boyyhbm/PlayDeck";

/// Что exe знает о собственной сборке (встраивает build.rs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildInfo {
    /// Семвер приложения из Cargo.toml.
    pub version: String,
    /// Номер запуска Actions (`GITHUB_RUN_NUMBER`), если exe
    /// собран в CI. Локальная сборка — `None`, не выдумываем.
    pub number: Option<u64>,
    /// Unix-время сборки, если build.rs смог его записать.
    pub built_at_unix: Option<i64>,
    /// Короткий git SHA сборки или "unknown".
    pub git_sha: String,
}

/// Метаданные текущей сборки из env, встроенных build.rs.
pub fn current_build() -> BuildInfo {
    BuildInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        number: parse_build_number(env!("PLAYDECK_BUILD_NUMBER")),
        built_at_unix: env!("PLAYDECK_BUILD_TIME_UNIX").parse().ok(),
        git_sha: env!("PLAYDECK_GIT_SHA").to_string(),
    }
}

fn parse_build_number(text: &str) -> Option<u64> {
    let text = text.trim();
    if text.is_empty() || !text.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

impl BuildInfo {
    /// Идентификатор сборки в том же виде, что тег релиза:
    /// `v<номер>` для CI-сборки, семвер для локальной. Этим же
    /// идентификатором помечается pending-маркер самообновления,
    /// чтобы новая версия узнала себя при первом старте.
    pub fn id(&self) -> String {
        match self.number {
            Some(number) => format!("v{number}"),
            None => self.version.clone(),
        }
    }

    /// Человеческая подпись для UI: «0.6.2 · сборка 123».
    pub fn display(&self, ru: bool) -> String {
        match self.number {
            Some(number) if ru => format!("{} · сборка {number}", self.version),
            Some(number) => format!("{} · build {number}", self.version),
            None => self.version.clone(),
        }
    }
}

/// Номер сборки из тега вида `v123` (схема релизов workflow).
/// Семверный тег (`v0.7.0`) и мусор — `None`.
pub fn parse_build_tag(tag: &str) -> Option<u64> {
    let digits = tag.trim().strip_prefix('v').unwrap_or(tag.trim());
    parse_build_number(digits)
}

/// Новее ли релиз текущей сборки. Чистая функция, покрыта тестами.
///
/// Порядок правил: номер сборки против номера тега (точный ответ
/// для CI-exe, включая собственный релиз того же запуска — он
/// опубликован позже сборки, но новее не является); семвер против
/// семвера; иначе дата публикации против даты сборки. Если
/// сравнить нечем — честное «не новее», обновление не выдумываем.
pub fn release_is_newer(tag: &str, published_at_unix: Option<i64>, current: &BuildInfo) -> bool {
    if let Some(release_number) = parse_build_tag(tag) {
        if let Some(current_number) = current.number {
            return release_number > current_number;
        }
        // Локальная сборка без номера: только дата.
        return match (published_at_unix, current.built_at_unix) {
            (Some(published), Some(built)) => published > built,
            _ => false,
        };
    }
    if let (Some(latest), Some(installed)) = (parse_version(tag), parse_version(&current.version)) {
        // parse_version терпим к мусору вида "v1" -> (1,0,0);
        // семверным считаем только тег с точками.
        if tag.contains('.') {
            return latest > installed;
        }
    }
    match (published_at_unix, current.built_at_unix) {
        (Some(published), Some(built)) => published > built,
        _ => false,
    }
}

/// Почему проверка обновлений не дала ответа. Каждый вариант —
/// своё сообщение пользователю (RU+EN через i18n-ключ) и своя
/// запись в логе; «обновлений нет» сюда не входит — это успешный
/// ответ с `is_newer == false`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateError {
    /// 404 от releases/latest: релизов ещё не публиковали (или
    /// репозиторий недоступен без токена). Сеть при этом жива.
    NoReleases,
    /// 403/429 с исчерпанным лимитом GitHub API.
    RateLimited { retry_after_secs: Option<u64> },
    /// Запрос не уложился в таймауты агента.
    Timeout,
    /// DNS/соединение/TLS: сети до GitHub нет. Детали — для лога.
    Network(String),
    /// GitHub ответил, но ответ не похож на релиз (битый JSON,
    /// нет тега). Детали — для лога.
    BadResponse(String),
    /// Прочий HTTP-статус (5xx GitHub и т.п.).
    Http(u16),
}

impl UpdateError {
    /// Ключ сообщения пользователю в таблице i18n.
    pub fn i18n_key(&self) -> &'static str {
        match self {
            UpdateError::NoReleases => "toast_update_no_releases",
            UpdateError::RateLimited { .. } => "toast_update_rate_limited",
            UpdateError::Timeout => "toast_update_timeout",
            UpdateError::Network(_) => "toast_update_network",
            UpdateError::BadResponse(_) | UpdateError::Http(_) => "toast_update_bad_response",
        }
    }

    /// Деталь для лога: точная причина, а не общий текст тоста.
    pub fn log_detail(&self) -> String {
        match self {
            UpdateError::NoReleases => {
                "GitHub releases/latest вернул 404: релизов ещё нет или репозиторий недоступен"
                    .into()
            }
            UpdateError::RateLimited { retry_after_secs } => match retry_after_secs {
                Some(secs) => format!("GitHub API rate limit, повтор через ~{secs} с"),
                None => "GitHub API rate limit (403/429)".into(),
            },
            UpdateError::Timeout => "проверка обновлений: таймаут запроса к GitHub".into(),
            UpdateError::Network(detail) => format!("проверка обновлений: сеть/DNS: {detail}"),
            UpdateError::BadResponse(detail) => {
                format!("проверка обновлений: непонятный ответ GitHub: {detail}")
            }
            UpdateError::Http(status) => {
                format!("проверка обновлений: GitHub вернул HTTP {status}")
            }
        }
    }

    /// Похоже ли на отсутствие сети (для офлайн-индикатора).
    /// 404/rate limit означают, что GitHub достижим.
    pub fn is_offline(&self) -> bool {
        matches!(self, UpdateError::Timeout | UpdateError::Network(_))
    }
}

/// Классификация HTTP-ответа releases/latest. `headers` — пары
/// (имя в нижнем регистре, значение), нужны для rate limit.
pub fn classify_http_status(
    status: u16,
    headers: &[(String, String)],
    now_unix: i64,
) -> Option<UpdateError> {
    match status {
        200..=299 => None,
        404 => Some(UpdateError::NoReleases),
        403 | 429 => {
            let header = |name: &str| {
                headers
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(name))
                    .map(|(_, value)| value.trim().to_string())
            };
            let remaining_zero = header("x-ratelimit-remaining").as_deref() == Some("0");
            let retry_after = header("retry-after").and_then(|v| v.parse::<u64>().ok());
            // 403 без признаков лимита — не лимит, а прочий отказ.
            if status == 429 || remaining_zero || retry_after.is_some() {
                let retry_after_secs = retry_after.or_else(|| {
                    header("x-ratelimit-reset")
                        .and_then(|v| v.parse::<i64>().ok())
                        .map(|reset| (reset - now_unix).max(0) as u64)
                });
                Some(UpdateError::RateLimited { retry_after_secs })
            } else {
                Some(UpdateError::Http(status))
            }
        }
        other => Some(UpdateError::Http(other)),
    }
}

/// Классификация транспортной ошибки ureq (до HTTP-ответа дело
/// не дошло или ответ оборвался).
pub fn classify_transport_error(error: &ureq::Error) -> UpdateError {
    match error {
        ureq::Error::Timeout(_) => UpdateError::Timeout,
        ureq::Error::HostNotFound => {
            UpdateError::Network("DNS: api.github.com не разрешается".into())
        }
        ureq::Error::StatusCode(status) => {
            // Агент проверки статусы ошибкой не делает, но если
            // сюда попали — классифицируем так же, как HTTP.
            classify_http_status(*status, &[], 0).unwrap_or(UpdateError::Http(*status))
        }
        other => UpdateError::Network(other.to_string()),
    }
}

/// Файл, приложенный к релизу GitHub.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
    /// SHA-256 из GitHub API (`digest: "sha256:..."`), если GitHub
    /// его отдаёт для этого ассета. `None` — хэш не опубликован.
    pub sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    /// Подпись релиза для UI: `v123` для сборки workflow,
    /// `0.7.0` для семверного релиза. Она же — идентификатор в
    /// pending-маркере самообновления (совпадает с BuildInfo::id
    /// новой сборки).
    pub latest: String,
    /// Тег релиза как опубликован.
    pub tag: String,
    pub url: String,
    pub is_newer: bool,
    /// Unix-время публикации релиза, если API его отдал.
    pub published_at_unix: Option<i64>,
    /// Ассеты релиза (для самообновления).
    pub assets: Vec<ReleaseAsset>,
}

impl UpdateInfo {
    /// Exe-ассет для самообновления: предпочитаем `playdeck.exe`,
    /// затем любой `*playdeck*.exe`, затем любой exe, кроме
    /// установщиков (`setup`/`installer` — их нельзя просто
    /// положить вместо текущего exe).
    pub fn exe_asset(&self) -> Option<&ReleaseAsset> {
        let exes: Vec<&ReleaseAsset> = self
            .assets
            .iter()
            .filter(|a| a.name.to_lowercase().ends_with(".exe"))
            .collect();
        exes.iter()
            .find(|a| a.name.eq_ignore_ascii_case("playdeck.exe"))
            .or_else(|| {
                exes.iter().find(|a| {
                    let name = a.name.to_lowercase();
                    name.contains("playdeck")
                        && !name.contains("setup")
                        && !name.contains("installer")
                })
            })
            .or_else(|| {
                exes.iter().find(|a| {
                    let name = a.name.to_lowercase();
                    !name.contains("setup") && !name.contains("installer")
                })
            })
            .copied()
    }

    /// Ассет с опубликованным хэшем для этого exe:
    /// `<exe>.sha256` или любой `*sha256*` рядом в релизе.
    pub fn hash_asset_for(&self, exe: &ReleaseAsset) -> Option<&ReleaseAsset> {
        let wanted = format!("{}.sha256", exe.name).to_lowercase();
        self.assets
            .iter()
            .find(|a| a.name.to_lowercase() == wanted)
            .or_else(|| {
                self.assets
                    .iter()
                    .find(|a| a.name.to_lowercase().contains("sha256"))
            })
    }

    /// Будет ли хэш скачанного exe проверен: digest из API или
    /// отдельный .sha256 ассет в релизе.
    pub fn hash_will_be_verified(&self) -> bool {
        match self.exe_asset() {
            Some(exe) => exe.sha256.is_some() || self.hash_asset_for(exe).is_some(),
            None => false,
        }
    }
}

/// Разобрать ассеты релиза из ответа GitHub API.
pub fn parse_assets(json: &serde_json::Value) -> Vec<ReleaseAsset> {
    let Some(assets) = json["assets"].as_array() else {
        return Vec::new();
    };
    assets
        .iter()
        .filter_map(|asset| {
            let name = asset["name"].as_str()?.to_string();
            let download_url = asset["browser_download_url"].as_str()?.to_string();
            let size = asset["size"].as_u64().unwrap_or(0);
            // B14: хэш обязателен, если опубликован. Digest есть, но
            // битый — это опубликованный хэш, который не сойдётся,
            // а не «хэша нет»: ставим заведомо невалидное значение,
            // проверка в perform_self_update отменит обновление.
            let sha256 = asset["digest"].as_str().map(|d| {
                let hash = d
                    .strip_prefix("sha256:")
                    .map(|h| h.trim().to_lowercase())
                    .filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()));
                hash.unwrap_or_else(|| "invalid-published-digest".to_string())
            });
            Some(ReleaseAsset {
                name,
                download_url,
                size,
                sha256,
            })
        })
        .collect()
}

/// ISO-8601 UTC из GitHub API (`2026-12-28T01:23:45Z`, иногда с
/// дробными секундами) в unix-время. Свой парсер: chrono в
/// проекте без tz-фич, а формат у GitHub фиксированный.
pub fn parse_iso8601_utc(text: &str) -> Option<i64> {
    let text = text.trim();
    let (date, time) = text.split_once('T')?;
    let mut date_parts = date.split('-');
    let year: i64 = date_parts.next()?.parse().ok()?;
    let month: i64 = date_parts.next()?.parse().ok()?;
    let day: i64 = date_parts.next()?.parse().ok()?;
    if date_parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let time = time.strip_suffix('Z')?;
    let time = time.split('.').next()?;
    let mut time_parts = time.split(':');
    let hour: i64 = time_parts.next()?.parse().ok()?;
    let minute: i64 = time_parts.next()?.parse().ok()?;
    let second: i64 = time_parts.next()?.parse().ok()?;
    if time_parts.next().is_some() || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    // Дни от эпохи: алгоритм days-from-civil (Howard Hinnant).
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hour * 3_600 + minute * 60 + second)
}

/// Разобрать ответ releases/latest. Ошибка — только если ответ
/// не похож на релиз; «обновлений нет» это `Ok` с is_newer=false.
pub fn parse_release_json(
    json: &serde_json::Value,
    current: &BuildInfo,
) -> Result<UpdateInfo, UpdateError> {
    let tag = json["tag_name"]
        .as_str()
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .ok_or_else(|| UpdateError::BadResponse("в ответе нет tag_name".into()))?
        .to_string();
    let published_at_unix = json["published_at"].as_str().and_then(parse_iso8601_utc);
    // Ссылка на релиз — только github.com нашего репозитория,
    // подменённый html_url не ведёт пользователя на чужой сайт.
    let url = json["html_url"]
        .as_str()
        .filter(|u| {
            u.to_lowercase()
                .starts_with(&format!("https://github.com/{}/", REPO.to_lowercase()))
        })
        .map(str::to_string)
        .unwrap_or_else(|| format!("https://github.com/{REPO}/releases"));
    // Подпись: номер сборки показываем с v (как тег), семвер — без.
    let latest = if parse_build_tag(&tag).is_some() {
        tag.clone()
    } else {
        tag.trim_start_matches('v').to_string()
    };
    Ok(UpdateInfo {
        is_newer: release_is_newer(&tag, published_at_unix, current),
        latest,
        tag,
        url,
        published_at_unix,
        assets: parse_assets(json),
    })
}

/// Блокирующая проверка (вызывать из фонового потока): последний
/// релиз публичного репозитория. Таймауты и User-Agent — в агенте
/// (src/net.rs), здесь заголовки GitHub API и классификация.
pub fn check_for_update() -> Result<UpdateInfo, UpdateError> {
    let current = current_build();
    let agent = crate::net::agent_status_ok();
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let mut resp = agent
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .call()
        .map_err(|e| classify_transport_error(&e))?;
    let status = resp.status().as_u16();
    let headers: Vec<(String, String)> = resp
        .headers()
        .iter()
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (name.as_str().to_lowercase(), value.to_string()))
        })
        .collect();
    let now_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    if let Some(error) = classify_http_status(status, &headers, now_unix) {
        return Err(error);
    }
    let text = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| classify_transport_error(&e))?;
    let json: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| UpdateError::BadResponse(format!("JSON не разбирается: {e}")))?;
    parse_release_json(&json, &current)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(number: Option<u64>, built_at_unix: Option<i64>) -> BuildInfo {
        BuildInfo {
            version: "0.6.2".into(),
            number,
            built_at_unix,
            git_sha: "abc123".into(),
        }
    }

    /// Фикстура в форме реального ответа releases/latest для
    /// релиза workflow: тег v<run_number>, один ассет playdeck.exe
    /// без .sha256, digest GitHub может отдавать, а может нет.
    fn release_fixture(tag: &str, published_at: &str) -> serde_json::Value {
        serde_json::json!({
            "tag_name": tag,
            "name": tag,
            "draft": false,
            "prerelease": false,
            "html_url": format!("https://github.com/boyyhbm/PlayDeck/releases/tag/{tag}"),
            "published_at": published_at,
            "assets": [{
                "name": "playdeck.exe",
                "browser_download_url": format!(
                    "https://github.com/boyyhbm/PlayDeck/releases/download/{tag}/playdeck.exe"
                ),
                "size": 12_345_678,
                "content_type": "application/octet-stream"
            }]
        })
    }

    #[test]
    fn build_tag_parsing_is_not_semver() {
        assert_eq!(parse_build_tag("v123"), Some(123));
        assert_eq!(parse_build_tag("123"), Some(123));
        assert_eq!(parse_build_tag("v0.7.0"), None);
        assert_eq!(parse_build_tag("v123-beta"), None);
        assert_eq!(parse_build_tag(""), None);
        assert_eq!(parse_build_tag("мусор"), None);
    }

    #[test]
    fn newer_by_build_number_not_by_date() {
        // Свой релиз того же запуска опубликован ПОЗЖЕ сборки,
        // но новее не является — иначе вечный цикл самообновления.
        let current = build(Some(123), Some(1_000));
        assert!(!release_is_newer("v123", Some(2_000), &current));
        assert!(!release_is_newer("v122", Some(2_000), &current));
        assert!(release_is_newer("v124", Some(500), &current));
    }

    #[test]
    fn newer_by_date_for_local_build_without_number() {
        let current = build(None, Some(1_000));
        assert!(release_is_newer("v123", Some(1_001), &current));
        assert!(!release_is_newer("v123", Some(1_000), &current));
        assert!(!release_is_newer("v123", Some(999), &current));
        // Сравнить нечем — обновление не выдумываем.
        assert!(!release_is_newer("v123", None, &current));
        assert!(!release_is_newer("v123", Some(2_000), &build(None, None)));
    }

    #[test]
    fn semver_release_still_compared_by_version() {
        let current = build(Some(123), Some(1_000));
        assert!(release_is_newer("v0.7.0", Some(500), &current));
        assert!(!release_is_newer("v0.6.2", Some(2_000), &current));
        assert!(!release_is_newer("v0.6.1", Some(2_000), &current));
    }

    #[test]
    fn parses_workflow_release_fixture() {
        let json = release_fixture("v124", "2026-12-28T01:00:00Z");
        let info = parse_release_json(&json, &build(Some(123), None)).unwrap();
        assert_eq!(info.latest, "v124");
        assert_eq!(info.tag, "v124");
        assert!(info.is_newer);
        assert!(info.url.ends_with("/releases/tag/v124"));
        let exe = info.exe_asset().expect("exe asset");
        assert_eq!(exe.name, "playdeck.exe");
        assert_eq!(exe.size, 12_345_678);
        // .sha256 в релизе workflow нет и digest не отдан:
        // хэш честно не будет проверен (диалог предупредит).
        assert!(!info.hash_will_be_verified());
        // Та же сборка — обновлений нет, это не ошибка.
        let info = parse_release_json(&json, &build(Some(124), None)).unwrap();
        assert!(!info.is_newer);
    }

    #[test]
    fn sha256_asset_when_it_appears_is_picked_up() {
        let mut json = release_fixture("v124", "2026-12-28T01:00:00Z");
        json["assets"].as_array_mut().unwrap().push(serde_json::json!({
            "name": "playdeck.exe.sha256",
            "browser_download_url": "https://github.com/boyyhbm/PlayDeck/releases/download/v124/playdeck.exe.sha256",
            "size": 80
        }));
        let info = parse_release_json(&json, &build(Some(123), None)).unwrap();
        assert!(info.hash_will_be_verified());
        assert_eq!(
            info.hash_asset_for(info.exe_asset().unwrap())
                .map(|a| a.name.as_str()),
            Some("playdeck.exe.sha256")
        );
    }

    #[test]
    fn bad_release_json_is_bad_response_not_no_update() {
        let current = build(Some(1), None);
        assert!(matches!(
            parse_release_json(&serde_json::json!({}), &current),
            Err(UpdateError::BadResponse(_))
        ));
        assert!(matches!(
            parse_release_json(&serde_json::json!({"message": "Not Found"}), &current),
            Err(UpdateError::BadResponse(_))
        ));
    }

    #[test]
    fn http_status_classification() {
        let now = 1_700_000_000;
        assert_eq!(classify_http_status(200, &[], now), None);
        assert_eq!(
            classify_http_status(404, &[], now),
            Some(UpdateError::NoReleases)
        );
        // Rate limit: remaining=0 + reset в будущем.
        let headers = vec![
            ("x-ratelimit-remaining".into(), "0".into()),
            ("x-ratelimit-reset".into(), (now + 600).to_string()),
        ];
        assert_eq!(
            classify_http_status(403, &headers, now),
            Some(UpdateError::RateLimited {
                retry_after_secs: Some(600)
            })
        );
        // 429 с retry-after.
        let headers = vec![("retry-after".into(), "120".into())];
        assert_eq!(
            classify_http_status(429, &headers, now),
            Some(UpdateError::RateLimited {
                retry_after_secs: Some(120)
            })
        );
        // 403 без признаков лимита — не выдаём за лимит.
        assert_eq!(
            classify_http_status(403, &[], now),
            Some(UpdateError::Http(403))
        );
        assert_eq!(
            classify_http_status(502, &[], now),
            Some(UpdateError::Http(502))
        );
        // Офлайн — только сеть/таймаут; 404 и лимит значат,
        // что GitHub достижим.
        assert!(!UpdateError::NoReleases.is_offline());
        assert!(!UpdateError::RateLimited {
            retry_after_secs: None
        }
        .is_offline());
        assert!(UpdateError::Timeout.is_offline());
        assert!(UpdateError::Network("dns".into()).is_offline());
        // У каждой ошибки свой ключ сообщения.
        let keys = [
            UpdateError::NoReleases.i18n_key(),
            UpdateError::RateLimited {
                retry_after_secs: None,
            }
            .i18n_key(),
            UpdateError::Timeout.i18n_key(),
            UpdateError::Network(String::new()).i18n_key(),
            UpdateError::BadResponse(String::new()).i18n_key(),
        ];
        let mut unique = keys.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), keys.len());
    }

    #[test]
    fn iso8601_parsing() {
        assert_eq!(parse_iso8601_utc("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_iso8601_utc("2026-12-28T01:00:00Z"),
            Some(1_798_419_600)
        );
        assert_eq!(
            parse_iso8601_utc("2026-12-28T01:00:00.123Z"),
            Some(1_798_419_600)
        );
        assert_eq!(parse_iso8601_utc("2026-13-01T00:00:00Z"), None);
        assert_eq!(parse_iso8601_utc("вчера"), None);
        assert_eq!(parse_iso8601_utc("2026-12-28"), None);
    }

    #[test]
    fn parses_release_assets_and_picks_exe() {
        let hash = "a".repeat(64);
        let json = serde_json::json!({
            "tag_name": "v0.5.0",
            "html_url": "https://github.com/boyyhbm/PlayDeck/releases/tag/v0.5.0",
            "assets": [
                {"name": "PlayDeck-Setup.exe", "browser_download_url": "https://x/setup", "size": 10},
                {"name": "playdeck.exe", "browser_download_url": "https://x/playdeck.exe",
                 "size": 12345, "digest": format!("sha256:{hash}")},
                {"name": "playdeck.exe.sha256", "browser_download_url": "https://x/hash", "size": 80}
            ]
        });
        let current = BuildInfo {
            version: "0.4.0".into(),
            number: None,
            built_at_unix: None,
            git_sha: "x".into(),
        };
        let info = parse_release_json(&json, &current).unwrap();
        assert_eq!(info.latest, "0.5.0");
        assert!(info.is_newer);
        let exe = info.exe_asset().expect("exe asset");
        assert_eq!(exe.name, "playdeck.exe");
        assert_eq!(exe.sha256.as_deref(), Some(hash.as_str()));
        assert!(info.hash_will_be_verified());
        // Релиз только с установщиком: самообновляться нечем.
        let setup_only = serde_json::json!({
            "tag_name": "v0.5.0",
            "assets": [{"name": "PlayDeck-Setup.exe",
                        "browser_download_url": "https://x/setup", "size": 10}]
        });
        let info = parse_release_json(&setup_only, &current).unwrap();
        assert!(info.exe_asset().is_none());
        assert!(!info.hash_will_be_verified());
        // Битый digest — опубликованный, но невалидный хэш:
        // обновление будет отменено проверкой, а не пойдёт без хэша.
        let bad = serde_json::json!({
            "tag_name": "v0.5.0",
            "assets": [{"name": "playdeck.exe", "browser_download_url": "https://x/e",
                        "size": 1, "digest": "sha256:xyz"}]
        });
        let info = parse_release_json(&bad, &current).unwrap();
        assert_eq!(
            info.exe_asset().unwrap().sha256.as_deref(),
            Some("invalid-published-digest")
        );
        assert!(info.hash_will_be_verified());
        // Подменённый html_url не ведёт на чужой сайт.
        let evil = serde_json::json!({
            "tag_name": "v0.5.0",
            "html_url": "https://evil.example/releases"
        });
        let info = parse_release_json(&evil, &current).unwrap();
        assert!(info.url.starts_with("https://github.com/boyyhbm/PlayDeck/"));
    }

    /// Живой запрос к публичному API: запускать вручную
    /// (`cargo test -- --ignored live_github`), в CI не ходит в сеть.
    #[test]
    #[ignore]
    fn live_github_latest_release_check() {
        let result = check_for_update();
        println!("live check: {result:?}");
        // Пока релизов нет — честный NoReleases, а не «нет сети»;
        // когда появятся — Ok с ассетом playdeck.exe. Network/
        // Timeout допустимы только как особенность окружения
        // (например, песочница с MITM-прокси, чей CA rustls с
        // webpki-roots не знает) — на машине пользователя с
        // прямым интернетом их быть не должно.
        match &result {
            Ok(info) => assert!(info.exe_asset().is_some(), "в релизе нет exe: {info:?}"),
            Err(UpdateError::NoReleases | UpdateError::Network(_) | UpdateError::Timeout) => {}
            Err(error) => panic!("неожиданная классификация живой проверки: {error:?}"),
        }
    }

    #[test]
    fn build_id_matches_release_tag_scheme() {
        assert_eq!(build(Some(123), None).id(), "v123");
        assert_eq!(build(None, None).id(), "0.6.2");
        assert_eq!(build(Some(123), None).display(true), "0.6.2 · сборка 123");
        assert_eq!(build(Some(123), None).display(false), "0.6.2 · build 123");
        assert_eq!(build(None, None).display(true), "0.6.2");
    }
}
