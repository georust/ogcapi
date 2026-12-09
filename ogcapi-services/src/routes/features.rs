use anyhow::Context;
use axum::{
    Json,
    extract::{Path, State},
    http::{
        HeaderMap, HeaderValue, StatusCode,
        header::{CONTENT_TYPE, LOCATION},
    },
};
use tracing::instrument;
use utoipa_axum::{router::OpenApiRouter, routes};

use ogcapi_types::{
    common::{
        Collection, Crs, Exception, Link, Linked,
        link_rel::{COLLECTION, NEXT, PREV, ROOT, SELF},
        media_type::{GEO_JSON, JSON},
    },
    features::{Feature, FeatureCollection, FeatureId, ItemQuery, Query},
};

use crate::{
    AppState, Error, Result,
    extractors::{Qs, RemoteUrl},
    util::{CONTENT_CRS, neighbours, url_plus_segments, url_replace_segments, write_lock},
};

const CONFORMANCE: [&str; 4] = [
    "http://www.opengis.net/spec/ogcapi-features-1/1.0/conf/core",
    "http://www.opengis.net/spec/ogcapi-features-1/1.0/conf/oas30",
    "http://www.opengis.net/spec/ogcapi-features-1/1.0/conf/geojson",
    "http://www.opengis.net/spec/ogcapi-features-2/1.0/conf/crs",
];

/// Create new item
#[utoipa::path(post, path = "/collections/{collectionId}/items", tag = "Data",
    params(
        ("collectionId" = String, Path, description = "local identifier of a collection")
    ),
    request_body = Feature,
    responses(
        (
            status = 201, description = "Created.", 
            headers(
                ("Location", description = "URI of the newly added resource.")
            )
        ),
        (
            status = 404, description = "The collection does not exist.",
            body = Exception, example = json!(Exception::new_from_status(404))
        ),
        (
            status = 409, description = "Already exists.", 
            body = Exception, example = json!(Exception::new_from_status(409))
        ),
        (
            status = 500, description = "A server error occurred.", 
            body = Exception, example = json!(Exception::new_from_status(500))
        )
    )
)]
async fn create(
    State(state): State<AppState>,
    RemoteUrl(url): RemoteUrl,
    Path(collection_id): Path<String>,
    Json(mut feature): Json<Feature>,
) -> Result<(StatusCode, HeaderMap)> {
    state
        .drivers
        .collections
        .read_collection(&collection_id)
        .await?
        .ok_or(Error::NotFound)?;
    feature.collection = Some(collection_id);

    let id = state.drivers.features.create_feature(&feature).await?;

    let location = url_plus_segments(url, &[&id])?;

    let mut headers = HeaderMap::new();
    headers.insert(
        LOCATION,
        location.as_str().parse().context("cannot parse location")?,
    );

    Ok((StatusCode::CREATED, headers))
}

/// Fetch a single feature
///
/// Fetch the feature with id `featureId` in the feature collection with id
/// `collectionId`.
#[utoipa::path(get, path = "/collections/{collectionId}/items/{featureId}", tag = "Data", 
    params(
        ("collectionId" = String, Path, description = "local identifier of a collection"),
        ("featureId" = String, Path, description = "local identifier of a feature"),
        ItemQuery
    ),
    responses(
        (
            status = 200,
            description = "fetch the feature with id `featureId` in the feature \
            collection with id `collectionId`", 
            body = Feature
        ),
        (
            status = 404, description = "The requested resource does not exist \
            on the server. For example, a path parameter had an incorrect value.", 
            body = Exception, example = json!(Exception::new_from_status(404))
        ),
        (
            status = 500, description = "A server error occurred.", 
            body = Exception, example = json!(Exception::new_from_status(500))
        )
    )
)]
async fn read(
    State(state): State<AppState>,
    RemoteUrl(url): RemoteUrl,
    Path((collection_id, id)): Path<(String, String)>,
    Qs(query): Qs<ItemQuery>,
) -> Result<(HeaderMap, Json<Feature>)> {
    let collection = state
        .drivers
        .collections
        .read_collection(&collection_id)
        .await?
        .ok_or(Error::NotFound)?;

    let crs = if let Some(crs) = query.crs {
        is_supported_crs(&collection, &crs)?;
        crs
    } else {
        Crs::default2d()
    };

    let mut feature = state
        .drivers
        .features
        .read_feature(&collection_id, &id, &crs)
        .await?
        .ok_or(Error::NotFound)?;

    feature.links.insert_or_update(&[
        Link::new(&url, SELF).mediatype(GEO_JSON),
        Link::new(url.join("../../..")?, ROOT).mediatype(JSON),
        Link::new(url_replace_segments(url.clone(), 2, &[])?, COLLECTION).mediatype(JSON),
    ]);
    feature.links.resolve_relative_links();

    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_CRS, content_crs(&crs)?);
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(GEO_JSON));

    Ok((headers, Json(feature)))
}

/// Update collection item
#[utoipa::path(put, path = "/collections/{collectionId}/items/{featureId}", tag = "Data",
    params(
        ("collectionId" = String, Path, description = "local identifier of a collection"),
        ("featureId" = String, Path, description = "local identifier of a feature")
    ),
    request_body = Feature,
    responses(
        (status = 204, description = "Successfuly updataed, no content."),
        (
            status = 404, description = "The collection or the feature does not exist.",
            body = Exception, example = json!(Exception::new_from_status(404))
        ),
        (
            status = 400, description = "General HTTP error response.", 
            body = Exception, example = json!(Exception::new_from_status(400))
        ),
        (
            status = 500, description = "A server error occurred.", 
            body = Exception, example = json!(Exception::new_from_status(500))
        )
    )
)]
async fn update(
    State(state): State<AppState>,
    Path((collection_id, id)): Path<(String, String)>,
    Json(mut feature): Json<Feature>,
) -> Result<StatusCode> {
    state
        .drivers
        .collections
        .read_collection(&collection_id)
        .await?
        .ok_or(Error::NotFound)?;
    // an id in the body other than the path's is refused
    match feature.id {
        Some(ref fid) if fid.to_string() != id => {
            return Err(Exception::new_from_status(StatusCode::BAD_REQUEST.as_u16())
                .detail(format!("the feature's id {fid} is not {id}"))
                .into());
        }
        Some(_) => {}
        None => feature.id = Some(FeatureId::String(id)),
    }

    feature.collection = Some(collection_id);

    state.drivers.features.update_feature(&feature).await?;

    Ok(StatusCode::NO_CONTENT)
}

/// Delete collection item
#[utoipa::path(delete, path = "/collections/{collectionId}/items/{featureId}", tag = "Data",
    params(
        ("collectionId" = String, Path, description = "local identifier of a collection"),
        ("featureId" = String, Path, description = "local identifier of a feature")
    ),
    responses(
        (status = 204, description = "Successfuly deleted, no content."),
        (
            status = 404, description = "The collection or the feature does not exist.",
            body = Exception, example = json!(Exception::new_from_status(404))
        ),
        (
            status = 400, description = "General HTTP error response.", 
            body = Exception, example = json!(Exception::new_from_status(400))
        ),
        (
            status = 500, description = "A server error occurred.", 
            body = Exception, example = json!(Exception::new_from_status(500))
        )
    )
)]
async fn remove(
    State(state): State<AppState>,
    Path((collection_id, id)): Path<(String, String)>,
) -> Result<StatusCode> {
    state
        .drivers
        .collections
        .read_collection(&collection_id)
        .await?
        .ok_or(Error::NotFound)?;
    state
        .drivers
        .features
        .delete_feature(&collection_id, &id)
        .await?;

    Ok(StatusCode::NO_CONTENT)
}

/// Fetch features
///
/// Fetch features of the feature collection with id `collectionId`.
///
/// Every feature in a dataset belongs to a collection. A dataset may consist
/// of multiple feature collections. A feature collection is often a collection
/// of features of a similar type, based on a common schema.
#[utoipa::path(get, path = "/collections/{collectionId}/items", tag = "Data", 
    params(
        ("collectionId" = String, Path, description = "local identifier of a collection"),
        Query,
    ),
    responses(
        (
            status = 200,
            description = "The response is a document consisting of features \
            in the collection. The features included in the response are \
            determined by the server based on the query parameters of the \
            request. To support access to larger collections without \
            overloading the client, the API supports paged access with links \
            to the next page, if more features are selected that the page size. \
            \n \
            The `bbox` and `datetime` parameter can be used to select only a \
            subset of the features in the collection (the features that are in \
            the bounding box or time interval). The `bbox` parameter matches \
            all features in the collection that are not associated with a \
            location, too. The `datetime` parameter matches all features in the \
            collection that are not associated with a time stamp or interval, too. \
            \n \
            The `limit` parameter may be used to control the subset of the selected \
            features that should be returned in the response, the page size. Each \
            page may include information about the number of selected and returned \
            features (`numberMatched` and `numberReturned`) as well as links to \
            support paging (link relation next).", 
            body = FeatureCollection),
        (
            status = 400, description = "General HTTP error response.", 
            body = Exception, example = json!(Exception::new_from_status(400))
        ),
        (
            status = 500, description = "A server error occurred.", 
            body = Exception, example = json!(Exception::new_from_status(500))
        )
    )
)]
#[instrument(skip(state, url, collection_id), level = "debug", fields(collection_id = %collection_id))]
async fn items(
    State(state): State<AppState>,
    RemoteUrl(mut url): RemoteUrl,
    Path(collection_id): Path<String>,
    Qs(mut query): Qs<Query>,
) -> Result<(HeaderMap, Json<FeatureCollection>)> {
    // limit: at least 1, and a larger one than the maximum is the maximum
    // (Part 1, /req/core/fc-limit-definition and /req/core/fc-limit-response-1 C);
    // a page of none would link to itself as the next
    query.limit = match query.limit {
        None => Some(10),
        Some(0) => {
            return Err(Exception::new_from_status(StatusCode::BAD_REQUEST.as_u16())
                .detail("limit is at least 1")
                .into());
        }
        Some(limit) => Some(limit.min(10_000)),
    };

    // offset
    if query.offset.is_none() {
        query.offset = Some(0);
    }

    // crs
    let collection = state
        .drivers
        .collections
        .read_collection(&collection_id)
        .await?
        .ok_or(Error::NotFound)?;
    let crs = if let Some(crs) = query.crs.as_ref() {
        is_supported_crs(&collection, crs)?;
        crs
    } else {
        &Crs::default2d()
    };
    // bbox-crs, one the collection offers too (Part 2,
    // /req/crs/fc-bbox-crs-valid-value)
    if let Some(bbox_crs) = query.bbox_crs.as_ref() {
        is_supported_crs(&collection, bbox_crs)?;
    }

    // queryables
    let queryables = state.drivers.features.queryables(&collection_id).await?;
    if !queryables.additional_properties {
        for prop in query.additional_parameters.keys() {
            if !queryables.queryables.contains_key(prop) {
                return Err(Exception::new_from_status(StatusCode::BAD_REQUEST.as_u16())
                    .detail(format!("Property {prop} is not queryable!"))
                    .into());
            }
        }
    }

    let mut fc = state
        .drivers
        .features
        .list_items(&collection_id, &query)
        .await?;

    fc.links.insert_or_update(&[
        Link::new(&url, SELF).mediatype(GEO_JSON),
        Link::new(url.join("../..")?, ROOT).mediatype(JSON),
        Link::new(url_replace_segments(url.clone(), 1, &[])?, COLLECTION).mediatype(JSON),
    ]);

    // pagination
    if let Some(limit) = query.limit
        && let Some(offset) = query.offset
    {
        let (previous, next) = neighbours(offset, limit, fc.features.len(), fc.number_matched);
        for (offset, rel) in [(previous, PREV), (next, NEXT)] {
            if let Some(offset) = offset {
                query.offset = Some(offset);
                url.set_query(Some(&page_query(&query)?));
                fc.links
                    .insert_or_update(&[Link::new(&url, rel).mediatype(GEO_JSON)]);
            }
        }
    }

    for feature in &mut fc.features {
        let id = feature
            .id
            .as_ref()
            .context("Feature should have id")?
            .to_string();
        feature.links.insert_or_update(&[
            Link::new(url_plus_segments(url.clone(), &[&id])?, SELF).mediatype(GEO_JSON),
            Link::new(url.join("../..")?, ROOT).mediatype(JSON),
            Link::new(url_replace_segments(url.clone(), 1, &[])?, COLLECTION).mediatype(JSON),
        ]);
    }

    let mut headers = HeaderMap::new();
    headers.insert(CONTENT_CRS, content_crs(crs)?);
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(GEO_JSON));

    Ok((headers, Json(fc)))
}

// /// Fetch queriables of a collection
// ///
// /// Fetch the feature with id `featureId` in the feature collection with id
// /// `collectionId`.
// #[utoipa::path(get, path = "/collections/{collectionId}/queryables", tag = "Schema",
//     params(
//         ("collectionId" = String, Path, description = "local identifier of a collection")
//     ),
//     responses(
//         (
//             status = 200,
//             description = "Fetch the queryable properties of the collection with id `collectionId`",
//             body = Queryables),
//         (
//             status = 404, description = "The requested resource does not exist \
//             on the server. For example, a path parameter had an incorrect value.",
//             body = Exception, example = json!(Exception::new_from_status(404))
//         ),
//         (
//             status = 500, description = "A server error occurred.",
//             body = Exception, example = json!(Exception::new_from_status(500))
//         )
//     )
// )]
// async fn queryables(
//     State(state): State<AppState>,
//     Path(collection_id): Path<String>,
// ) -> Result<Json<Queryables>> {
//     let queryables = state.drivers.features.queryables(&collection_id).await?;

//     Ok(Json(queryables))
// }

/// The query of a link to another page: it selects what this one does.
fn page_query(query: &Query) -> Result<String> {
    Ok(serde_qs::to_string(query).context("a query as the query of a link")?)
}

/// The `Content-Crs` header of a response in `crs` (Part 2,
/// /req/crs/ogc-crs-header).
fn content_crs(crs: &Crs) -> Result<HeaderValue> {
    Ok(format!("<{crs}>")
        .parse()
        .context("a CRS as a header value")?)
}

/// A refusal of a system the collection doesn't offer (Part 2).
fn is_supported_crs(collection: &Collection, crs: &Crs) -> Result<()> {
    if collection.crs.contains(crs) {
        Ok(())
    } else {
        Err(Error::ApiException(
            (StatusCode::BAD_REQUEST, format!("Unsupported CRS `{crs}`")).into(),
        ))
    }
}

pub(crate) fn router(state: &AppState) -> OpenApiRouter<AppState> {
    write_lock(&state.conformance).extend(&CONFORMANCE);

    OpenApiRouter::new()
        .routes(routes!(items, create))
        .routes(routes!(read, update, remove))
}
