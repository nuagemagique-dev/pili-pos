use thiserror::Error;

#[derive(Debug, Error)]
pub enum ApiError {
    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("pili-api returned {status}: {body}")]
    Api { status: u16, body: String },

    #[error("pili-api refused the token")]
    Unauthorized,

    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("order rules: {0}")]
    Orders(#[from] pos_hubrise::HubriseError),

    #[error("configuration: {0}")]
    Config(String),

    #[error("catalog: {0}")]
    Catalog(String),
}

pub type Result<T> = std::result::Result<T, ApiError>;
