use axum::{
    Json,
    http::{HeaderValue, StatusCode, header::CONTENT_TYPE},
    response::{IntoResponse, Response},
};
use hyper::HeaderMap;

use ogcapi_types::common::{Exception, media_type::PROBLEM_JSON};

/// A common error type that can be used throughout the API.
///
/// Can be returned in a `Result` from an API handler function.
#[derive(thiserror::Error, Debug)]
#[non_exhaustive]
pub enum Error {
    /// Return `404 Not Found`
    #[error("not found")]
    NotFound,

    /// Return `500 Internal Server Error` on a `anyhow::Error`, unless it holds an
    /// [`Exception`], which keeps its status (see `From<anyhow::Error>`).
    #[error("an internal server error occurred")]
    Anyhow(anyhow::Error),

    /// Return `500 Internal Server Error` on a `url::ParseError`.
    #[error("an internal server error occurred")]
    Url(#[from] url::ParseError),

    /// Return `500 Internal Server Error` on a `serde_qs::Error`.
    #[error("an internal server error occurred")]
    Qs(#[from] serde_qs::Error),

    /// Custom Exception
    #[error("an OGC API exception occurred")]
    ApiException(Box<Exception>),
}

impl Error {
    fn status_code(&self) -> StatusCode {
        match self {
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::ApiException(exception) => exception
                .status
                .and_then(|status| StatusCode::from_u16(status).ok())
                .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            _ => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl From<Exception> for Error {
    fn from(value: Exception) -> Self {
        Self::ApiException(Box::new(value))
    }
}

/// A driver refuses a request with an [`Exception`] in its `anyhow::Error`,
/// answered with its status: a `404` for a feature that doesn't exist, say,
/// or a `412` for a write whose `If-Match` doesn't hold.
impl From<anyhow::Error> for Error {
    fn from(value: anyhow::Error) -> Self {
        match value.downcast::<Exception>() {
            Ok(exception) => Self::ApiException(Box::new(exception)),
            Err(error) => Self::Anyhow(error),
        }
    }
}

/// An error answered as a problem document (`application/problem+json`, RFC
/// 9457) of its exception, with its status.
impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let status = self.status_code();
        let exception = Exception::from(self);

        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static(PROBLEM_JSON));

        (status, headers, Json(exception)).into_response()
    }
}

/// An internal error is logged with its cause and answered with its kind
/// only, so that no text of a store, a path or a query reaches the client.
impl From<Error> for Exception {
    fn from(value: Error) -> Self {
        match value {
            Error::Anyhow(ref e) => tracing::error!("Generic error: {:?}", e),
            Error::Url(ref e) => tracing::error!("Url error: {:?}", e),
            Error::Qs(ref e) => tracing::error!("Query string error: {:?}", e),
            Error::ApiException(exception) => {
                tracing::debug!("OGCAPI exception: {exception}");
                return *exception;
            }
            Error::NotFound => {}
        }
        Exception::new_from_status(value.status_code().as_u16()).detail(value.to_string())
    }
}
