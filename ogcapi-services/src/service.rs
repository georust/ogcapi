use std::{any::Any, collections::HashSet, convert::Infallible, net::SocketAddr, sync::Arc};

use anyhow::Context;
use axum::{
    Json,
    body::Body,
    extract::Request,
    http::{
        StatusCode,
        header::{
            AUTHORIZATION, CONTENT_LENGTH, CONTENT_TYPE, COOKIE, PROXY_AUTHORIZATION, SET_COOKIE,
        },
    },
    response::{AppendHeaders, IntoResponse, Response},
    routing::Route,
};
use tokio::net::TcpListener;
use tower::{ServiceBuilder, util::BoxCloneSyncServiceLayer};
use tower_http::{
    ServiceBuilderExt,
    catch_panic::CatchPanicLayer,
    compression::CompressionLayer,
    cors::CorsLayer,
    map_response_body::MapResponseBodyLayer,
    request_id::MakeRequestUuid,
    sensitive_headers::SetSensitiveRequestHeadersLayer,
    trace::{DefaultMakeSpan, TraceLayer},
};
use utoipa::OpenApi as _;
use utoipa_axum::router::OpenApiRouter;
use utoipa_swagger_ui::SwaggerUi;

use ogcapi_types::common::Exception;

use crate::{ApiDoc, AppState, Config, Error, routes};
#[cfg(feature = "postgres")]
use crate::{ConfigParser, state::Drivers};

/// OGC API Services
pub struct Service {
    pub(crate) state: AppState,
    pub(crate) router: OpenApiRouter<AppState>,
    listener: TcpListener,
    middleware: BoxCloneSyncServiceLayer<Route, Request, Response, Infallible>,
    /// Prevent multiple additions of the same API to the service, which would cause duplicate routes and documentation.
    added_apis: HashSet<ApiType>,
}

impl Service {
    /// Create a new service by reading the configuration from environment variables and command line arguments.
    /// Proceeds to call [`try_new()`](Self::try_new) with the parsed configuration and application state.
    #[cfg(feature = "postgres")]
    pub async fn try_new_from_env() -> Result<Self, anyhow::Error> {
        // config
        let config = Config::parse();

        // drivers
        let drivers = Drivers::try_new_from_env().await?;

        // state
        let state = AppState::new(drivers).await;

        Service::try_new(&config, state).await
    }

    /// Create a new service with the given configuration and application state.
    ///
    /// This function sets up the router, listener, and middleware stack for the service.
    /// It also adds a fallback route for handling requests to unknown paths.
    /// The service is not started yet, you need to call [`serve()`](Self::serve) to start the server.
    ///
    /// Note, this function only adds the common routes to the router, you need to call the respective API functions (e.g. [`collections_api()`](Self::collections_api) or [`all_apis()`](Self::all_apis)) to add the specific API routes to the router.
    pub async fn try_new(config: &Config, state: AppState) -> Result<Self, anyhow::Error> {
        // router
        let router = OpenApiRouter::<AppState>::with_openapi(ApiDoc::openapi());

        let router = router.merge(routes::common::router());

        // add a fallback service for handling routes to unknown paths
        let router = router.fallback(handler_404);

        // listen
        let listener = TcpListener::bind((config.host.as_str(), config.port)).await?;

        Ok(Service {
            state,
            router,
            listener,
            middleware: default_middleware(),
            added_apis: HashSet::new(),
        })
    }

    #[must_use]
    pub fn collections_api(mut self) -> Self {
        if self.added_apis.insert(ApiType::Collections) {
            self.router = self.router.merge(routes::collections::router(&self.state));
        }
        self
    }

    #[cfg(feature = "features")]
    #[must_use]
    pub fn features_api(mut self) -> Self {
        if self.added_apis.insert(ApiType::Features) {
            self.router = self.router.merge(routes::features::router(&self.state));
        }
        self
    }

    #[cfg(feature = "edr")]
    #[must_use]
    pub fn edr_api(mut self) -> Self {
        if self.added_apis.insert(ApiType::Edr) {
            self.router = self.router.merge(routes::edr::router(&self.state));
        }
        self
    }

    #[cfg(feature = "styles")]
    #[must_use]
    pub fn styles_api(mut self) -> Self {
        if self.added_apis.insert(ApiType::Styles) {
            self.router = self.router.merge(routes::styles::router(&self.state));
        }
        self
    }

    #[cfg(feature = "stac")]
    #[must_use]
    pub fn stac_api(mut self) -> Self {
        if self.added_apis.insert(ApiType::Stac) {
            self.router = self.router.merge(routes::stac::router(&self.state));
        }
        self
    }

    #[cfg(feature = "tiles")]
    #[must_use]
    pub fn tiles_api(mut self) -> Self {
        if self.added_apis.insert(ApiType::Tiles) {
            self.router = self.router.merge(routes::tiles::router(&self.state));
        }
        self
    }

    #[cfg(feature = "processes")]
    #[must_use]
    pub fn processes_api(mut self) -> Self {
        if self.added_apis.insert(ApiType::Processes) {
            self.router = self.router.merge(routes::processes::router(&self.state));
        }
        self
    }

    /// Add all available APIs to the service
    #[must_use]
    pub fn all_apis(mut self) -> Self {
        self = self.collections_api();

        #[cfg(feature = "features")]
        {
            self = self.features_api();
        }

        #[cfg(feature = "edr")]
        {
            self = self.edr_api();
        }

        #[cfg(feature = "styles")]
        {
            self = self.styles_api();
        }

        #[cfg(feature = "stac")]
        {
            self = self.stac_api();
        }

        #[cfg(feature = "tiles")]
        {
            self = self.tiles_api();
        }

        #[cfg(feature = "processes")]
        {
            self = self.processes_api();
        }

        self
    }

    /// Allows modifying the router after the service has been set up, e.g., to add custom routes.
    /// This can also be used to modify the `OpenAPI` documentation, e.g., for modifying the [`info`](utoipa::openapi::info) fields or changing the [`server`](utoipa::openapi::server) URLs.
    pub fn get_router_mut(&mut self) -> &mut OpenApiRouter<AppState> {
        &mut self.router
    }

    /// Get a mutable reference to the middleware, allowing for modification of the middleware layers.
    pub fn get_middleware_mut(
        &mut self,
    ) -> &mut BoxCloneSyncServiceLayer<Route, Request, Response, Infallible> {
        &mut self.middleware
    }

    /// Serve application
    pub async fn serve(self) -> Result<(), anyhow::Error> {
        // api documentation
        let (router, api) = self.router.split_for_parts();

        let openapi = Arc::new(api);

        let router =
            router.merge(SwaggerUi::new("/swagger").url("/api_v3.1", openapi.as_ref().clone()));

        // add state
        let router = router.layer(self.middleware).with_state(self.state);

        // serve
        tracing::info!(
            "listening on http://{}",
            self.listener.local_addr()?.to_string()
        );

        axum::serve::serve(self.listener, router)
            .with_graceful_shutdown(shutdown_signal())
            .await
            .context("failed to serve application")?;

        Ok(())
    }

    // helper function to get randomized port
    #[doc(hidden)]
    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.listener.local_addr()
    }
}

fn default_middleware() -> BoxCloneSyncServiceLayer<Route, Request, Response, Infallible> {
    let inner = ServiceBuilder::new()
        .set_x_request_id(MakeRequestUuid)
        .layer(SetSensitiveRequestHeadersLayer::new([
            AUTHORIZATION,
            PROXY_AUTHORIZATION,
            COOKIE,
            SET_COOKIE,
        ]))
        .layer(TraceLayer::new_for_http().make_span_with(DefaultMakeSpan::new()))
        .layer(CompressionLayer::new())
        .layer(CorsLayer::permissive())
        .layer(CatchPanicLayer::custom(handle_panic))
        .propagate_x_request_id()
        .layer(axum::middleware::map_response(as_exception))
        .into_inner();

    let inner = (MapResponseBodyLayer::new(Body::new), inner); // erase complex type after compression layer

    BoxCloneSyncServiceLayer::new(inner)
}

/// Custom 404 handler
async fn handler_404() -> impl IntoResponse {
    Error::NotFound
}

/// A refusal of axum's own (a path, a query or a body that doesn't parse, a
/// method not allowed) answered as an exception, as every other refusal is,
/// with the headers it has (a 405's `Allow`).
async fn as_exception(response: Response) -> Response {
    let status = response.status();
    let plain = response
        .headers()
        .get(CONTENT_TYPE)
        .is_none_or(|content_type| content_type.as_bytes().starts_with(b"text/plain"));
    if !status.is_client_error() || !plain {
        return response;
    }
    let (mut parts, body) = response.into_parts();
    let detail = axum::body::to_bytes(body, 64 * 1024)
        .await
        .unwrap_or_default();
    let mut exception = Exception::new_from_status(status.as_u16());
    if !detail.is_empty() {
        exception = exception.detail(String::from_utf8_lossy(&detail));
    }
    let answer = Error::from(exception).into_response();
    parts.headers.remove(CONTENT_LENGTH);
    parts.headers.extend(answer.headers().clone());
    let (_, body) = answer.into_parts();
    Response::from_parts(parts, body)
}

/// A panic is logged with its message and answered without it.
#[allow(
    clippy::needless_pass_by_value,
    reason = "required by `CatchPanicLayer`"
)]
fn handle_panic(err: Box<dyn Any + Send + 'static>) -> Response<Body> {
    let details = if let Some(s) = err.downcast_ref::<String>() {
        s.as_str()
    } else if let Some(&s) = err.downcast_ref::<&str>() {
        s
    } else {
        "Unknown panic message"
    };
    tracing::error!("Panic: {details}");

    let body = Exception::new_from_status(StatusCode::INTERNAL_SERVER_ERROR.as_u16())
        .detail("an internal server error occurred");

    (
        StatusCode::INTERNAL_SERVER_ERROR,
        AppendHeaders([(CONTENT_TYPE, "application/json")]),
        Json(body),
    )
        .into_response()
}

/// Handle shutdown signals
async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }

    tracing::debug!("signal received, starting graceful shutdown");
}

#[derive(Debug, Hash, PartialEq, Eq)]
enum ApiType {
    Collections,
    #[cfg(feature = "features")]
    Features,
    #[cfg(feature = "edr")]
    Edr,
    #[cfg(feature = "styles")]
    Styles,
    #[cfg(feature = "stac")]
    Stac,
    #[cfg(feature = "tiles")]
    Tiles,
    #[cfg(feature = "processes")]
    Processes,
}

#[cfg(test)]
mod tests {
    use axum::{
        Router,
        body::Body,
        extract::Path,
        http::{Request, StatusCode, header::ALLOW},
        routing::get,
    };
    use tower::ServiceExt;

    use super::default_middleware;

    #[tokio::test]
    async fn axum_s_refusals_are_exceptions() {
        let app = Router::new()
            .route(
                "/{n}",
                get(|Path(n): Path<u8>| async move { n.to_string() }),
            )
            .layer(default_middleware());

        let path = app
            .clone()
            .oneshot(Request::get("/x").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(path.status(), StatusCode::BAD_REQUEST);
        assert_eq!(path.headers()["content-type"], "application/problem+json");

        let method = app
            .oneshot(Request::post("/1").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(method.status(), StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(method.headers()["content-type"], "application/problem+json");
        assert!(method.headers().contains_key(ALLOW));
    }
}
