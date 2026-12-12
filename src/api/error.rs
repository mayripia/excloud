#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("network error: {0}")]
    Network(#[from] reqwest::Error),
    #[error("http {status}: {body}")]
    Status { status: u16, body: String },
    #[error("authentication required")]
    AuthRequired,
    #[error("unavailable in this region")]
    GeoBlocked,
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Other(String),
}

impl ApiError {
    pub fn user_message(&self) -> String {
        use crate::i18n::choose;
        match self {
            Self::Network(_) => choose(
                "No connection to SoundCloud. Check your network/DoH.".into(),
                "Нет соединения с SoundCloud. Проверьте сеть/DoH.".into(),
            ),
            Self::AuthRequired => choose(
                "Session expired — import the cookies again.".into(),
                "Сессия истекла — импортируйте cookies заново.".into(),
            ),
            Self::GeoBlocked => choose(
                "This track is unavailable in your region. Try a proxy.".into(),
                "Трек недоступен в вашем регионе. Попробуйте через прокси.".into(),
            ),
            Self::Status { status: 403, .. } => choose(
                "SoundCloud rejected the request (403). A geo-block is possible.".into(),
                "SoundCloud отклонил запрос (403). Возможна геоблокировка.".into(),
            ),
            Self::Status { status: 429, .. } => choose(
                "Too many requests, please wait a bit.".into(),
                "Слишком много запросов, подождите немного.".into(),
            ),
            Self::Status { status, .. } => {
                crate::trf!("SoundCloud error (HTTP {status}).", "Ошибка SoundCloud (HTTP {status}).")
            }
            Self::Json(_) | Self::Other(_) => crate::trf!("Error: {self}", "Ошибка: {self}"),
        }
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
