use anyhow::Context;
use axum::{
    Json,
    extract::{Path, State},
    http::{StatusCode, header::LOCATION},
};
use hyper::HeaderMap;
use utoipa_axum::{router::OpenApiRouter, routes};

#[cfg(feature = "tiles")]
use ogcapi_types::common::link_rel::TILESETS_VECTOR;
use ogcapi_types::common::{
    Collection, Collections, Crs, Exception, Link, Linked, Query,
    link_rel::{DATA, ITEMS, ROOT, SELF},
    media_type::{GEO_JSON, JSON},
};

use crate::{
    AppState, Error, Result,
    extractors::{Qs, RemoteUrl},
    util::{url_plus_segments, write_lock},
};

const CONFORMANCE: [&str; 5] = [
    "http://www.opengis.net/spec/ogcapi-common-1/1.0/conf/core",
    "http://www.opengis.net/spec/ogcapi-common-1/1.0/conf/landingPage",
    "http://www.opengis.net/spec/ogcapi-common-1/1.0/conf/oas30",
    // "http://www.opengis.net/spec/ogcapi-common-1/1.0/conf/html",
    "http://www.opengis.net/spec/ogcapi-common-2/1.0/conf/json",
    "http://www.opengis.net/spec/ogcapi-common-2/1.0/conf/collections",
];

/// Create new collection metadata
#[utoipa::path(post, path = "/collections", tag = "Collections", 
    request_body = Collection,
    responses(
        (
            status = 201, description = "Created.", 
            headers(
                ("Location", description = "URI of the newly added resource.")
            )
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
    RemoteUrl(url): RemoteUrl,
    State(state): State<AppState>,
    Json(collection): Json<Collection>,
) -> Result<(StatusCode, HeaderMap)> {
    if state
        .drivers
        .collections
        .read_collection(&collection.id)
        .await?
        .is_some()
    {
        return Err(Error::ApiException(
            (
                StatusCode::CONFLICT,
                format!("Collection with id `{}` already exists.", collection.id),
            )
                .into(),
        ));
    }

    let id = state
        .drivers
        .collections
        .create_collection(&collection)
        .await?;

    let location = url_plus_segments(url, &[&id])?;

    let mut headers = HeaderMap::new();
    headers.insert(
        LOCATION,
        location.as_str().parse().context("Cannot parse location")?,
    );

    Ok((StatusCode::CREATED, headers))
}

/// Get collection metadata
///
/// Describe the feature collection with id `collectionId`
#[utoipa::path(get, path = "/collections/{collectionId}", tag = "Collections", 
    params(
        ("collectionId" = String, Path, description = "local identifier of a collection")
    ),
    responses(
        (
            status = 200,
            description = "Information about the feature collection with id \
                `collectionId`. \
                \n\nThe response contains a link to the items in the collection \
                (path `/collections/{collectionId}/items`, link relation `items`) \
                as well as key information about the collection. This \
                information includes: \
                \n* A local identifier for the collection that is unique for \
                the dataset; \
                \n* A list of coordinate reference systems (CRS) in which \
                geometries may be returned by the server. The first CRS is \
                the default coordinate reference system (the default is always \
                WGS 84 with axis order longitude/latitude); \
                \n* An optional title and description for the collection; \
                \n* An optional extent that can be used to provide an indication \
                of the spatial and temporal extent of the collection - typically \
                derived from the data; \
                \n* An optional indicator about the type of the items in the \
                collection (the default value, if the indicator is not provided, \
                is 'feature').", 
            body = Collection),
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
async fn read(
    RemoteUrl(url): RemoteUrl,
    State(state): State<AppState>,
    Path(collection_id): Path<String>,
) -> Result<Json<Collection>> {
    let mut collection = state
        .drivers
        .collections
        .read_collection(&collection_id)
        .await?
        .ok_or(Error::NotFound)?;

    collection.links.insert_or_update(&[
        Link::new(&url, SELF),
        Link::new(url.join("..")?, ROOT).mediatype(JSON),
    ]);

    #[cfg(not(feature = "stac"))]
    {
        let items_url = url_plus_segments(url.clone(), &["items"])?;
        let items_link = Link::new(items_url, ITEMS).mediatype(GEO_JSON);
        collection.links.insert_or_update(&[items_link]);
    }

    #[cfg(feature = "tiles")]
    {
        let tiles_url = url_plus_segments(url.clone(), &["tiles"])?;
        let tiles_link = Link::new(tiles_url, TILESETS_VECTOR).mediatype(JSON);
        collection.links.insert_or_update(&[tiles_link]);
    }

    // a catalog kept among the collections has no items
    #[cfg(feature = "stac")]
    if collection.r#type.as_deref() != Some("Catalog") {
        let items_url = url_plus_segments(url.clone(), &["items"])?;
        let items_link = Link::new(items_url, ITEMS).mediatype(GEO_JSON);
        collection.links.insert_or_update(&[items_link]);
    }

    collection.links.resolve_relative_links();

    Ok(Json(collection))
}

/// Update collection metadata
#[utoipa::path(put, path = "/collections/{collectionId}", tag = "Collections",
    params(
        ("collectionId" = String, Path, description = "local identifier of a collection")
    ),
    responses(
        (status = 204, description = "Successfuly updataed, no content."),
        (
            status = 404, description = "The collection does not exist.",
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
    Path(collection_id): Path<String>,
    Json(mut collection): Json<Collection>,
) -> Result<StatusCode> {
    collection.id = collection_id;

    state
        .drivers
        .collections
        .update_collection(&collection)
        .await?;

    Ok(StatusCode::NO_CONTENT)
}

/// Delete collection metadata
#[utoipa::path(delete, path = "/collections/{collectionId}", tag = "Collections",
    params(
        ("collectionId" = String, Path, description = "local identifier of a collection")
    ),
    request_body = Collection,
    responses(
        (status = 204, description = "Successfuly deleted, no content."),
        (
            status = 404, description = "The collection does not exist.",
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
    Path(collection_id): Path<String>,
    State(state): State<AppState>,
) -> Result<StatusCode> {
    state
        .drivers
        .collections
        .delete_collection(&collection_id)
        .await?;

    Ok(StatusCode::NO_CONTENT)
}

/// The feature collections in the dataset.
#[utoipa::path(get, path = "/collections", tag = "Capabilities", 
    responses(
        (
            status = 200,
            description = "The feature collections shared by this API. \
            \n\nThe dataset is organized as one or more feature collections. \
            This resource provides information about and access to the \
            collections. \
            \n\nThe response contains the list of collections. For each \
            collection, a link to the items in the collection (path \
            `/collections/{collectionId}/items`, link relation `items`) as \
            well as key information about the collection. This information \
            includes: \
            \n* A local identifier for the collection that is unique for \
            the dataset; \
            \n* A list of coordinate reference systems (CRS) in which \
            geometries may be returned by the server. The first CRS is the \
            default coordinate reference system (the default is always WGS 84 \
            with axis order longitude/latitude); \
            \n* An optional title and description for the collection; \
            \n* An optional extent that can be used to provide an indication \
            of the spatial and temporal extent of the collection - typically \
            derived from the data; \
            \n* An optional indicator about the type of the items in the \
            collection (the default value, if the indicator is not provided, \
            is 'feature').", 
            body = Collections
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
async fn collections(
    Qs(query): Qs<Query>,
    RemoteUrl(url): RemoteUrl,
    State(state): State<AppState>,
) -> Result<Json<Collections>> {
    let mut collections = state.drivers.collections.list_collections(&query).await?;

    for collection in &mut collections.collections {
        collection.links.insert_or_update(&[
            Link::new(url_plus_segments(url.clone(), &[&collection.id])?, SELF).mediatype(JSON),
            Link::new(url.join(".")?, ROOT).mediatype(JSON),
            Link::new(
                url_plus_segments(url.clone(), &[&collection.id, "items"])?,
                ITEMS,
            )
            .mediatype(GEO_JSON),
            #[cfg(feature = "tiles")]
            Link::new(
                url_plus_segments(url.clone(), &[&collection.id, "tiles"])?,
                TILESETS_VECTOR,
            )
            .mediatype(JSON),
        ]);

        collection.links.resolve_relative_links();
    }

    collections.links = vec![
        Link::new(&url, SELF).mediatype(JSON).title("this document"),
        Link::new(url.join(".")?, ROOT).mediatype(JSON),
    ];

    // the systems of the collections listed, each once (Part 2,
    // /req/crs/crs-global-list)
    let mut crs: Vec<Crs> = Vec::new();
    for system in collections.collections.iter().flat_map(|c| &c.crs) {
        if !crs.contains(system) {
            crs.push(system.clone());
        }
    }
    collections.crs = crs;

    Ok(Json(collections))
}

pub(crate) fn router(state: &AppState) -> OpenApiRouter<AppState> {
    let mut root = write_lock(&state.root);
    root.links.push(
        Link::new("collections", DATA)
            .title("Metadata about the resource collections")
            .mediatype(JSON),
    );

    write_lock(&state.conformance).extend(&CONFORMANCE);

    OpenApiRouter::new()
        .routes(routes!(collections, create))
        .routes(routes!(read, update, remove))
}
