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

    /// An order pili-api sent that the POS refuses as it is (never a
    /// local fault): kept aside, never retried by itself.
    #[error("order refused: {0}")]
    Invalid(String),
}

impl ApiError {
    /// An error of the order itself (it cannot be read, or the POS refuses
    /// it), as opposed to a local or passing fault (the database, the
    /// network) after which the same order is tried again.
    pub fn is_order_fault(&self) -> bool {
        matches!(
            self,
            Self::Json(_)
                | Self::Invalid(_)
                | Self::Orders(
                    pos_hubrise::HubriseError::Json(_) | pos_hubrise::HubriseError::Other(_)
                )
        )
    }
}

pub type Result<T> = std::result::Result<T, ApiError>;
