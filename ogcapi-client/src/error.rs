use thiserror::Error;

use ogcapi_types::common::Exception;

/// Errors which can occur when fetching, and decoding OGCAPI entities.
#[derive(Error, Debug)]
#[non_exhaustive]
pub enum Error {
    #[error("Encountered a request error: {0}")]
    RequestError(#[from] reqwest::Error),

    #[error("Encountered url parse error")]
    UrlError(#[from] url::ParseError),

    #[error("Encountered a query string error")]
    QueryStringError(#[from] serde_qs::Error),

    #[error("Encountered a serialization error: {0}")]
    DeserializationError(#[from] serde_json::Error),

    #[error("Encountered a client error: {0}")]
    ClientError(String),

    #[error("Encountered a server error: {0}")]
    ServerError(String),

    #[error("Encountered an exception: {0}")]
    ExceptionError(#[from] Box<Exception>),

    #[error("Unsupported: {0}")]
    UnsupportedError(String),
}
