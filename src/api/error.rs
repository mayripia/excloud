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
        match self {
            Self::Network(_) => "Нет соединения с SoundCloud. Проверьте сеть/DoH.".into(),
            Self::AuthRequired => "Сессия истекла — импортируйте cookies заново.".into(),
            Self::GeoBlocked => "Трек недоступен в вашем регионе. Попробуйте через прокси.".into(),
            Self::Status { status: 403, .. } => {
                "SoundCloud отклонил запрос (403). Возможна геоблокировка.".into()
            }
            Self::Status { status: 429, .. } => {
                "Слишком много запросов, подождите немного.".into()
            }
            Self::Status { status, .. } => format!("Ошибка SoundCloud (HTTP {status})."),
            Self::Json(_) | Self::Other(_) => format!("Ошибка: {self}"),
        }
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
