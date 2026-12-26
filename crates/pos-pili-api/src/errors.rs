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
    /// network) after which the same order is tried again. A row the order
    /// needs and the database does not have is its own fault too: reading
    /// it again changes nothing, and the orders behind it must come in.
    pub fn is_order_fault(&self) -> bool {
        matches!(
            self,
            Self::Json(_)
                | Self::Invalid(_)
                | Self::Db(rusqlite::Error::QueryReturnedNoRows)
                | Self::Orders(
                    pos_hubrise::HubriseError::Json(_)
                        | pos_hubrise::HubriseError::Other(_)
                        | pos_hubrise::HubriseError::Db(rusqlite::Error::QueryReturnedNoRows)
                )
        )
    }
}

pub type Result<T> = std::result::Result<T, ApiError>;

#[cfg(test)]
mod tests {
    use super::*;
    use pos_hubrise::HubriseError;
    use rusqlite::Error::{InvalidQuery, QueryReturnedNoRows};

    #[test]
    fn a_missing_row_is_the_orders_fault_and_a_broken_database_is_not() {
        assert!(ApiError::from(QueryReturnedNoRows).is_order_fault());
        assert!(ApiError::from(HubriseError::from(QueryReturnedNoRows)).is_order_fault());
        assert!(!ApiError::from(InvalidQuery).is_order_fault());
        assert!(!ApiError::from(HubriseError::from(InvalidQuery)).is_order_fault());
        assert!(!ApiError::Unauthorized.is_order_fault());
    }
}
