//! Общий HTTP-агент с таймаутами: ни один сетевой запрос PlayDeck
//! не может висеть бесконечно и держать фоновый поток.

use std::time::Duration;

/// Агент с жёсткими таймаутами: соединение 5 с, весь запрос 15 с.
pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .proxy(ureq::Proxy::try_from_env())
        .user_agent(concat!("PlayDeck/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_global(Some(Duration::from_secs(15)))
        .timeout_per_read(Some(Duration::from_secs(10)))
        .build()
        .into()
}
