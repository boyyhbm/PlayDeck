//! Общий HTTP-агент с таймаутами: ни один сетевой запрос PlayDeck
//! не может висеть бесконечно и держать фоновый поток.

use std::time::Duration;

/// rustls без провайдера по умолчанию (ureq rustls-no-provider):
/// ставим ring один раз на процесс до первого запроса.
fn ensure_crypto_provider() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // ring без post-quantum: осознанный обмен против aws-lc
        // (кросс-сборка windows-gnu), для GitHub/Steam API достаточно.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

/// Агент с жёсткими таймаутами: соединение 5 с, весь запрос 15 с.
pub fn agent() -> ureq::Agent {
    ensure_crypto_provider();
    ureq::Agent::config_builder()
        .proxy(ureq::Proxy::try_from_env())
        .user_agent(concat!("PlayDeck/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(15)))
        .timeout_per_read(Some(Duration::from_secs(10)))
        .build()
        .into()
}

/// Тот же агент, но HTTP-статусы 4xx/5xx не превращаются в
/// ошибку: вызывающий сам читает статус и заголовки (проверке
/// обновлений нужно различать 404 «нет релизов», 403 rate limit
/// с `x-ratelimit-reset` и прочие ответы GitHub).
pub fn agent_status_ok() -> ureq::Agent {
    ensure_crypto_provider();
    ureq::Agent::config_builder()
        .proxy(ureq::Proxy::try_from_env())
        .user_agent(concat!("PlayDeck/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(15)))
        .timeout_per_read(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .build()
        .into()
}

/// Агент для больших скачиваний (самообновление): общий таймаут
/// 5 минут, но зависание чтения всё равно ловится per-read.
pub fn agent_long() -> ureq::Agent {
    ensure_crypto_provider();
    ureq::Agent::config_builder()
        .proxy(ureq::Proxy::try_from_env())
        .user_agent(concat!("PlayDeck/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(300)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .build()
        .into()
}
