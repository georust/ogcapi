use crate::{Error, util::PREFERENCE_APPLIED};
use axum::{
    Json,
    body::Body,
    extract::{FromRequest, Request},
    http::{HeaderValue, StatusCode},
    response::{IntoResponse, IntoResponseParts, Response, ResponseParts},
};
use hyper::header::{self, InvalidHeaderValue, LINK, LOCATION};
use ogcapi_processes::DynProcessor;
use ogcapi_processes::Processor;
use ogcapi_types::{
    common::{Exception, Link},
    processes::{ExecuteResult, ExecuteResults, InlineOrRefData, StatusInfo},
};
use std::convert::Infallible;
use std::fmt::Write;
use std::sync::Arc;

pub(crate) struct ProcessResultsResponse {
    pub results: ExecuteResults,
    pub response_mode: ogcapi_types::processes::Response,
}

pub(crate) enum ProcessExecuteResponse {
    Synchronous {
        results: ProcessResultsResponse,
        was_preferred_execution_mode: bool,
    },
    Asynchronous {
        status_info: StatusInfo,
        was_preferred_execution_mode: bool,
        status_url: String,
    },
}

impl ProcessExecuteResponse {
    fn preference_header(&self) -> PreferredResponseHeader {
        match self {
            ProcessExecuteResponse::Synchronous {
                was_preferred_execution_mode: true,
                ..
            } => PreferredResponseHeader::RespondSync,
            ProcessExecuteResponse::Asynchronous {
                was_preferred_execution_mode: true,
                ..
            } => PreferredResponseHeader::RespondAsync,
            _ => PreferredResponseHeader::None,
        }
    }
}

/// Add Preference-Applied header to response based on negotiated execution mode.
///
/// cf. <https://datatracker.ietf.org/doc/html/rfc7240#section-3>
enum PreferredResponseHeader {
    RespondSync,
    RespondAsync,
    None,
}

impl IntoResponseParts for PreferredResponseHeader {
    type Error = Infallible;

    fn into_response_parts(self, mut res: ResponseParts) -> Result<ResponseParts, Self::Error> {
        match self {
            PreferredResponseHeader::RespondSync => {
                res.headers_mut()
                    .insert(PREFERENCE_APPLIED, HeaderValue::from_static("respond-sync"));
            }
            PreferredResponseHeader::RespondAsync => {
                res.headers_mut().insert(
                    PREFERENCE_APPLIED,
                    HeaderValue::from_static("respond-async"),
                );
            }
            PreferredResponseHeader::None => { /* nothing to do */ }
        }

        Ok(res)
    }
}

struct LocationHeader(Result<HeaderValue, InvalidHeaderValue>);

impl LocationHeader {
    fn new(status_url: &str) -> Self {
        Self(status_url.parse())
    }
}

impl IntoResponseParts for LocationHeader {
    type Error = (StatusCode, String);

    fn into_response_parts(self, mut res: ResponseParts) -> Result<ResponseParts, Self::Error> {
        match self.0 {
            Err(e) => {
                return Err((
                    StatusCode::INTERNAL_SERVER_ERROR,
                    format!("failed to create Location header: {e}"),
                ));
            }
            Ok(location) => res.headers_mut().insert(LOCATION, location),
        };

        Ok(res)
    }
}

impl IntoResponse for ProcessResultsResponse {
    fn into_response(self) -> Response {
        if let ogcapi_types::processes::Response::Document = self.response_mode {
            let results = ogcapi_types::processes::Results::Json {
                results: self
                    .results
                    .into_iter()
                    .map(|(name, result)| (name, result.data))
                    .collect(),
            };
            return Json(results).into_response();
        }

        match self.results.len() {
            0 => (StatusCode::NO_CONTENT, Body::empty()).into_response(),
            1 => {
                let (_, result) = self.results.into_iter().next().expect("checked");
                SingleResponse(result).into_response()
            }
            _ => MultipartResponse::new(self.results).into_response(),
        }
    }
}

impl IntoResponse for ProcessExecuteResponse {
    fn into_response(self) -> Response {
        let preference_header = self.preference_header();

        match self {
            ProcessExecuteResponse::Synchronous {
                results,
                was_preferred_execution_mode: _,
            } => (preference_header, results).into_response(),
            ProcessExecuteResponse::Asynchronous {
                status_info,
                was_preferred_execution_mode: _,
                status_url,
            } => {
                let location_header = LocationHeader::new(&status_url);

                // `/req/core/process-execute-success-async`
                (
                    StatusCode::CREATED,
                    location_header,
                    preference_header,
                    Json(status_info),
                )
                    .into_response()
            }
        }
    }
}

struct SingleResponse(ExecuteResult);

impl IntoResponse for SingleResponse {
    fn into_response(self) -> Response {
        let ExecuteResult { output: _, data } = self.0;

        if let InlineOrRefData::Link(link) = data {
            // Cf. link header <https://datatracker.ietf.org/doc/html/rfc8288>
            return (StatusCode::NO_CONTENT, LinkHeader(link), Body::empty()).into_response();
        }

        let body = to_binary(data);
        (
            StatusCode::OK,
            [(header::CONTENT_TYPE, body.content_type)],
            Body::from(body.data),
        )
            .into_response()
    }
}

struct LinkHeader(Link);

impl IntoResponseParts for LinkHeader {
    type Error = (StatusCode, String);

    fn into_response_parts(self, mut res: ResponseParts) -> Result<ResponseParts, Self::Error> {
        fn add_quoted_string(header: &mut String, key: &str, value: &str) {
            header.push_str("; ");
            header.push_str(key);
            header.push_str("=\"");
            for c in value.chars() {
                if c == '"' || c == '\\' {
                    header.push('\\');
                }
                header.push(c);
            }
            header.push('"');
        }

        let link = self.0;

        let mut link_header = String::from("<");
        link_header.push_str(&link.href);
        link_header.push('>');

        add_quoted_string(&mut link_header, "rel", &link.rel);

        if let Some(type_) = &link.r#type {
            add_quoted_string(&mut link_header, "type", type_);
        }
        if let Some(href_lang) = &link.hreflang {
            add_quoted_string(&mut link_header, "hreflang", href_lang);
        }

        if let Some(title) = &link.title {
            add_quoted_string(&mut link_header, "title", title);
        }

        if let Some(length) = link.length {
            let _ = write!(link_header, "; length={length}");
        }

        match link_header.parse() {
            Ok(header_value) => {
                res.headers_mut().insert(LINK, header_value);
                Ok(res)
            }
            Err(e) => Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("failed to create Link header: {e}"),
            )),
        }
    }
}

struct MultipartResponse {
    parts: ExecuteResults,
    boundary: Option<String>,
}
impl MultipartResponse {
    fn new(parts: ExecuteResults) -> Self {
        Self {
            parts,
            boundary: None,
        }
    }

    #[cfg(test)]
    fn new_with_boundary(parts: ExecuteResults, boundary: String) -> Self {
        Self {
            parts,
            boundary: Some(boundary),
        }
    }
}

/// The results as one `multipart/related` body (RFC 2046, RFC 2387), its
/// boundary in the content type, each part named by its `Content-ID`
/// (RFC 2392).
impl IntoResponse for MultipartResponse {
    fn into_response(self) -> Response {
        let boundary = self
            .boundary
            .unwrap_or_else(|| format!("ogcapi-{}", uuid::Uuid::new_v4().simple()));

        let parts = self.parts;
        #[cfg(test)]
        let parts = parts
            .into_iter()
            .collect::<std::collections::BTreeMap<_, _>>();

        let mut body = Vec::new();
        for (name, result) in parts {
            body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
            let (headers, data) = to_part(result.data);
            for (name, value) in &headers {
                body.extend_from_slice(name.as_str().as_bytes());
                body.extend_from_slice(b": ");
                body.extend_from_slice(value.as_bytes());
                body.extend_from_slice(b"\r\n");
            }
            body.extend_from_slice(format!("Content-ID: <{name}>\r\n\r\n").as_bytes());
            body.extend_from_slice(&data);
            body.extend_from_slice(b"\r\n");
        }
        body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

        (
            StatusCode::OK,
            [(
                header::CONTENT_TYPE,
                format!("multipart/related; boundary=\"{boundary}\""),
            )],
            Body::from(body),
        )
            .into_response()
    }
}

struct BinaryData {
    data: Vec<u8>,
    content_type: String,
}

/// The headers and the content of a part of a multipart body: a link as its
/// `Link` header with no content, a value as its content of its type.
fn to_part(data: InlineOrRefData) -> (axum::http::HeaderMap, Vec<u8>) {
    match data {
        InlineOrRefData::Link(link) => {
            let link_response = (LinkHeader(link), ()).into_response();
            (link_response.headers().clone(), Vec::new())
        }
        data => {
            let body = to_binary(data);
            let mut headers = axum::http::HeaderMap::new();
            if let Ok(content_type) = HeaderValue::from_str(&body.content_type) {
                headers.insert(header::CONTENT_TYPE, content_type);
            }
            (headers, body.data)
        }
    }
}

fn to_binary(data: InlineOrRefData) -> BinaryData {
    match data {
        InlineOrRefData::InputValueNoObject(ivno) => input_value_no_object_to_binary(ivno),
        InlineOrRefData::Link(_link) => BinaryData {
            data: Vec::new(),
            content_type: String::new(),
        },
        InlineOrRefData::QualifiedInputValue(qiv) => qualified_input_value_to_binary(qiv),
    }
}

fn input_value_no_object_to_binary(
    ivno: ogcapi_types::processes::InputValueNoObject,
) -> BinaryData {
    match ivno {
        ogcapi_types::processes::InputValueNoObject::String(s) => BinaryData {
            data: s.into_bytes(),
            content_type: "text/plain; charset=utf-8".to_string(),
        },
        ogcapi_types::processes::InputValueNoObject::Integer(i) => BinaryData {
            data: i.to_string().into_bytes(),
            content_type: "text/plain; charset=utf-8".to_string(),
        },
        ogcapi_types::processes::InputValueNoObject::Number(f) => BinaryData {
            data: f.to_string().into_bytes(),
            content_type: "text/plain; charset=utf-8".to_string(),
        },
        ogcapi_types::processes::InputValueNoObject::Boolean(b) => BinaryData {
            data: b.to_string().into_bytes(),
            content_type: "text/plain; charset=utf-8".to_string(),
        },
        ogcapi_types::processes::InputValueNoObject::Array(items) => {
            // TODO: verify correct serialization
            BinaryData {
                data: items.join(",").into_bytes(),
                content_type: "application/json".to_string(),
            }
        }
        ogcapi_types::processes::InputValueNoObject::Bbox(bounding_box) => {
            // TODO: verify correct serialization
            BinaryData {
                data: serde_json::to_vec(&bounding_box).unwrap_or_default(),
                content_type: "application/json".to_string(),
            }
        }
    }
}

fn qualified_input_value_to_binary(
    qiv: ogcapi_types::processes::QualifiedInputValue,
) -> BinaryData {
    match qiv.value {
        ogcapi_types::processes::InputValue::InputValueNoObject(value) => {
            let mut binary_data = input_value_no_object_to_binary(value);
            // TODO: verify that this is enough to respect the format
            if let Some(media_type) = qiv.format.media_type {
                binary_data.content_type = media_type;

                if let Some(encoding) = qiv.format.encoding {
                    binary_data.content_type.push_str("; charset=");
                    binary_data.content_type.push_str(&encoding);
                }
            }
            binary_data
        }
        ogcapi_types::processes::InputValue::Object(object) => {
            // TODO: verify correct serialization
            BinaryData {
                data: serde_json::to_vec(&object).unwrap_or_default(),
                content_type: "application/json".to_string(),
            }
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
#[must_use]
pub struct ValidParams<T>(pub T);

impl<T, S> FromRequest<S> for ValidParams<T>
where
    T: FromRequest<S>,
    T::Rejection: std::fmt::Display,
    S: Send + Sync,
{
    type Rejection = Error;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        let json = T::from_request(req, state).await;

        match json {
            Ok(value) => Ok(ValidParams(value)),
            Err(rejection) => {
                // let response_body = rejection.body_text();
                Err(Exception::new("InvalidParameterValue")
                    .status(400)
                    .title("InvalidParameterValue")
                    .detail(format!(
                        "The following parameters are not recognized: {rejection}",
                    ))
                    .into())
            }
        }
    }
}

pub trait IntoArcProcessor {
    fn into_arc_processor(self) -> Arc<dyn DynProcessor>;
}

impl<T> IntoArcProcessor for Arc<T>
where
    T: Processor + Sized + 'static,
{
    fn into_arc_processor(self) -> Arc<dyn DynProcessor> {
        let processor: Arc<dyn DynProcessor> = self;
        processor
    }
}

impl<T> IntoArcProcessor for Box<T>
where
    T: Processor + Sized + 'static,
{
    fn into_arc_processor(self) -> Arc<dyn DynProcessor> {
        let processor: Box<dyn DynProcessor> = self;
        Arc::from(processor)
    }
}

impl IntoArcProcessor for Box<dyn DynProcessor> {
    fn into_arc_processor(self) -> Arc<dyn DynProcessor> {
        let processor: Box<dyn DynProcessor> = self;
        Arc::from(processor)
    }
}

impl IntoArcProcessor for Arc<dyn DynProcessor> {
    fn into_arc_processor(self) -> Arc<dyn DynProcessor> {
        self
    }
}

#[cfg(test)]
mod tests {

    use super::*;
    use ogcapi_types::processes::Output;
    use std::collections::HashMap;

    #[test]
    fn it_creates_link_headers() {
        let link = Link::new("http://example.com", "examp\"le");
        let response = (LinkHeader(link), ()).into_response();
        assert_eq!(
            response.headers().get("Link").unwrap(),
            "<http://example.com>; rel=\"examp\\\"le\""
        );
    }

    #[tokio::test]
    async fn it_creates_multipart_response() {
        let mut results = HashMap::new();
        results.insert(
            "output1".to_string(),
            ExecuteResult {
                output: Output {
                    format: None,
                    transmission_mode: ogcapi_types::processes::TransmissionMode::Value,
                },
                data: InlineOrRefData::InputValueNoObject(
                    ogcapi_types::processes::InputValueNoObject::String("Hello".to_string()),
                ),
            },
        );
        results.insert(
            "output2".to_string(),
            ExecuteResult {
                output: Output {
                    format: None,
                    transmission_mode: ogcapi_types::processes::TransmissionMode::Value,
                },
                data: InlineOrRefData::InputValueNoObject(
                    ogcapi_types::processes::InputValueNoObject::Integer(42),
                ),
            },
        );

        let multipart_response =
            MultipartResponse::new_with_boundary(results, "boundary-boundary-boundary".into());
        let response = multipart_response.into_response();

        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "multipart/related; boundary=\"boundary-boundary-boundary\""
        );

        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body_str: String = String::from_utf8(body.as_ref().to_vec()).unwrap();

        assert_eq!(
            body_str,
            concat!(
                "--boundary-boundary-boundary\r\n",
                "content-type: text/plain; charset=utf-8\r\n",
                "Content-ID: <output1>\r\n\r\n",
                "Hello\r\n",
                "--boundary-boundary-boundary\r\n",
                "content-type: text/plain; charset=utf-8\r\n",
                "Content-ID: <output2>\r\n\r\n",
                "42\r\n",
                "--boundary-boundary-boundary--\r\n"
            )
        );
    }
}
