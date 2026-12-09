use anyhow::Context;
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode},
};
use hyper::header::CONTENT_TYPE;
use url::Url;
use utoipa_axum::{router::OpenApiRouter, routes};

use ogcapi_types::{
    common::{
        Bbox, Exception, Link, Linked,
        link_rel::{COLLECTION, NEXT, PREV, ROOT, SEARCH, SELF},
        media_type::{GEO_JSON, JSON},
    },
    features::FeatureCollection,
    stac::{SearchBody, SearchParams},
};

use crate::{
    AppState, Error, Result,
    extractors::{Qs, RemoteUrl},
    util::{neighbours, url_plus_segments, write_lock},
};

/// Search STAC items with simple filtering.
///
/// Retrieve Items matching filters. Intended as a shorthand API for simple
/// queries.
///
/// This method is required to implement.
///
/// If this endpoint is implemented on a server, it is required to add a
/// link referring to this endpoint with `rel` set to `search` to the
/// `links` array in `GET /`. As `GET` is the default method, the `method`
/// may not be set explicitly in the link.
#[utoipa::path(get, path = "/search", tag = "Item Search", 
    params(SearchParams),
    responses(
        (
            status = 200,
            description = "A feature collection.", 
            body = FeatureCollection
        ),
        (
            status = 500, description = "A server error occurred.", 
            body = Exception, example = json!(Exception::new_from_status(500))
        )
    )
)]
pub(crate) async fn search_get(
    State(state): State<AppState>,
    Qs(params): Qs<SearchParams>,
    RemoteUrl(url): RemoteUrl,
) -> Result<(HeaderMap, Json<FeatureCollection>)> {
    search(params, url, state).await
}

/// Search STAC items with full-featured filtering.
///
/// Retrieve Items matching filters. Intended as the standard, full-featured
/// query API.
///
/// This method is optional to implement, but recommended.
///
/// If this endpoint is implemented on a server, it is required to add a
/// link referring to this endpoint with `rel` set to `search` and `method`
/// set to `POST` to the `links` array in `GET /`.
#[utoipa::path(post, path = "/search", tag = "Item Search", 
    request_body = SearchBody,
    responses(
        (
            status = 200,
            description = "A feature collection.", 
            body = FeatureCollection
        ),
        (
            status = 500, description = "A server error occurred.", 
            body = Exception, example = json!(Exception::new_from_status(500))
        )
    )
)]
pub(crate) async fn search_post(
    State(state): State<AppState>,
    RemoteUrl(url): RemoteUrl,
    Json(params): Json<SearchBody>,
) -> Result<(HeaderMap, Json<FeatureCollection>)> {
    search(params.into(), url, state).await
}

pub(crate) async fn search(
    mut params: SearchParams,
    mut url: Url,
    state: AppState,
) -> Result<(HeaderMap, Json<FeatureCollection>)> {
    tracing::debug!("{:#?}", params);

    // Limit
    if let Some(limit) = params.limit {
        if !(1..10001).contains(&limit) {
            return Err(Error::ApiException(
                (
                    StatusCode::BAD_REQUEST,
                    "query parameter `limit` not in range 1 to 10000".to_string(),
                )
                    .into(),
            ));
        }
    } else {
        // default
        params.limit = Some(100);
    }

    // Bbox
    if let Some(bbox) = params.bbox.as_ref() {
        match bbox {
            Bbox::Bbox2D(bbox) => {
                if bbox[0] > bbox[2] || bbox[1] > bbox[3] {
                    return Err(Error::ApiException(
                        (
                            StatusCode::BAD_REQUEST,
                            "query parameter `bbox` not valid".to_string(),
                        )
                            .into(),
                    ));
                }
            }
            Bbox::Bbox3D(bbox) => {
                if bbox[0] > bbox[3] || bbox[1] > bbox[4] || bbox[2] > bbox[5] {
                    return Err(Error::ApiException(
                        (
                            StatusCode::BAD_REQUEST,
                            "query parameter `bbox` not valid".to_string(),
                        )
                            .into(),
                    ));
                }
            }
        }
    }

    let mut fc = state.drivers.stac.search(&params).await?;

    fc.links.insert_or_update(&[
        Link::new(&url, SELF).mediatype(GEO_JSON),
        Link::new(url.join("../..")?, ROOT).mediatype(JSON),
    ]);

    // pagination
    if let Some(limit) = params.limit {
        if params.offset.is_none() {
            params.offset = Some(0);
        }

        if let Some(offset) = params.offset {
            let (offset, limit) = (
                usize::try_from(offset).context("offset")?,
                usize::try_from(limit).context("limit")?,
            );
            let (previous, next) = neighbours(offset, limit, fc.features.len(), fc.number_matched);
            for (offset, rel) in [(previous, PREV), (next, NEXT)] {
                if let Some(offset) = offset {
                    params.offset = Some(offset as u64);
                    url.set_query(Some(&serde_qs::to_string(&params)?));
                    fc.links
                        .insert_or_update(&[Link::new(&url, rel).mediatype(GEO_JSON)]);
                }
            }
        }
    }

    for feature in &mut fc.features {
        let collection = feature
            .collection
            .as_ref()
            .context("Feature should have collection")?;
        let id = feature
            .id
            .as_ref()
            .context("Feature should have id")?
            .to_string();
        let root = url.join(".")?;
        feature.links.insert_or_update(&[
            Link::new(
                url_plus_segments(root.clone(), &["collections", collection, "items", &id])?,
                SELF,
            )
            .mediatype(GEO_JSON),
            Link::new(&root, ROOT).mediatype(JSON),
            Link::new(
                url_plus_segments(root.clone(), &["collections", collection])?,
                COLLECTION,
            )
            .mediatype(JSON),
        ]);
    }

    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(GEO_JSON));

    Ok((headers, Json(fc)))
}

const CONFORMANCE: [&str; 5] = [
    "https://api.stacspec.org/v1.0.0-rc.1/core",
    "https://api.stacspec.org/v1.0.0-rc.1/item-search",
    "https://api.stacspec.org/v1.0.0-rc.1/collections",
    "https://api.stacspec.org/v1.0.0-rc.1/ogcapi-features",
    "https://api.stacspec.org/v1.0.0-rc.1/browseable",
];

/// The routes of the STAC API. Served, the landing page is its root catalog,
/// links its search, and lists the classes the service conforms to.
pub(crate) fn router(state: &AppState) -> OpenApiRouter<AppState> {
    write_lock(&state.conformance).extend(&CONFORMANCE);
    let mut root = write_lock(&state.root);
    root.catalog();
    root.links.push(
        Link::new("search", SEARCH)
            .title("URI for the STAC API - Item Search endpoint")
            .mediatype(JSON),
    );
    drop(root);

    OpenApiRouter::new().routes(routes!(search_get, search_post))
}
