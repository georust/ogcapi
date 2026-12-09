use std::sync::LazyLock;

use anyhow::Context;
use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, header::CONTENT_TYPE},
    response::{IntoResponse, Response},
};
use url::Url;
use utoipa_axum::{router::OpenApiRouter, routes};

use ogcapi_types::{
    common::{
        Exception, Link,
        link_rel::{ITEM, SELF, TILESETS_VECTOR, TILING_SCHEME},
        media_type::{JSON, MVT},
    },
    tiles::{
        CollectionTileParams, DataType, TileMatrixSet, TileMatrixSetId, TileMatrixSetItem,
        TileMatrixSets, TileParams, TileQuery, TileSet, TileSetItem, TileSets,
    },
};

use crate::{
    AppState, Error, Result,
    extractors::{Qs, RemoteUrl},
    util::write_lock,
};

const CONFORMANCE: [&str; 7] = [
    "http://www.opengis.net/spec/ogcapi-tiles-1/1.0/conf/core",
    "http://www.opengis.net/spec/ogcapi-tiles-1/1.0/conf/tileset",
    "http://www.opengis.net/spec/ogcapi-tiles-1/1.0/conf/tilesets-list",
    "http://www.opengis.net/spec/ogcapi-tiles-1/1.0/conf/dataset-tilesets",
    "http://www.opengis.net/spec/ogcapi-tiles-1/1.0/conf/geodata-tilesets",
    "http://www.opengis.net/spec/ogcapi-tiles-1/1.0/conf/collection-selection",
    // "http://www.opengis.net/spec/ogcapi-tiles-1/1.0/conf/jpeg",
    // "http://www.opengis.net/spec/ogcapi-tiles-1/1.0/conf/png",
    "http://www.opengis.net/spec/ogcapi-tiles-1/1.0/conf/mvt",
    // "http://www.opengis.net/spec/ogcapi-tiles-1/1.0/conf/geojson",
    // "http://www.opengis.net/spec/ogcapi-tiles-1/1.0/conf/tiff",
    // "http://www.opengis.net/spec/ogcapi-tiles-1/1.0/conf/netcdf",
];

const WEB_MERCARTOR_QUAD: &[u8] = include_bytes!("../../assets/tms/WebMercartorQuad.json");

/// The tile matrix sets served, in the order they are listed.
static TMS: LazyLock<[TileMatrixSet; 1]> = LazyLock::new(|| {
    [WEB_MERCARTOR_QUAD].map(|definition| serde_json::from_slice(definition).expect("parse tms"))
});

/// The tile matrix set `id`, if it is served.
fn served(id: &TileMatrixSetId) -> Option<&'static TileMatrixSet> {
    TMS.iter().find(|tms| tms.id == *id)
}

/// Retrieve the list of available tiling schemes (tile matrix sets)
#[utoipa::path(get, path = "/tileMatrixSets", tag = "Tiling Schemes",
    responses(
        (
            status = 200,
            description = "List of tile matrix sets (tiling schemes).", 
            body = TileMatrixSets
        ),
        (
            status = 500, description = "A server error occurred.", 
            body = Exception, example = json!(Exception::new_from_status(500))
        )
    )
)]
async fn tile_matrix_sets(RemoteUrl(url): RemoteUrl) -> Result<Json<TileMatrixSets>> {
    let tile_matrix_sets = TMS
        .iter()
        .map(|tms| {
            let url = url.join(&format!("tileMatrixSets/{}", tms.id))?;
            Ok(TileMatrixSetItem {
                id: Some(tms.id.clone()),
                title: tms.title.clone(),
                links: vec![Link::new(url, TILING_SCHEME)],
                ..Default::default()
            })
        })
        .collect::<Result<_>>()?;

    Ok(Json(TileMatrixSets { tile_matrix_sets }))
}

/// Retrieve the definition of the specified tiling scheme (tile matrix set)
#[utoipa::path(get, path = "/tileMatrixSets/{tileMatrixSetId}", tag = "Tiling Schemes",
    params(
        (
            "tileMatrixSetId" = TileMatrixSetId, Path,
            description = "Identifier for a supported TileMatrixSet"
        ),
    ),
    responses(
        (
            status = 200,
            description = "Tile matrix sets (tiling scheme).", 
            body = TileMatrixSet
        ),
        (
            status = 404,
            description = "The requested tile matrix set id was not found",
            body = Exception, example = json!(Exception::new_from_status(404))
        ),
        (
            status = 500, description = "A server error occurred.", 
            body = Exception, example = json!(Exception::new_from_status(500))
        )
    )
)]
async fn tile_matrix_set(Path(id): Path<TileMatrixSetId>) -> Result<Json<TileMatrixSet>> {
    served(&id).map(|tms| Json(tms.to_owned())).ok_or_else(|| {
        Exception::new_from_status(404)
            .detail(format!("no tile matrix set `{id}` here"))
            .into()
    })
}

/// Retrieve a list of available vector tilesets for the dataset
#[utoipa::path(get, path = "/tiles", tag = "Vector Tiles",
    responses(
        (
            status = 200,
            description = "List of available tilesets.", 
            body = TileSets
        ),
        (
            status = 500, description = "A server error occurred.", 
            body = Exception, example = json!(Exception::new_from_status(500))
        )
    )
)]
async fn tiles(RemoteUrl(url): RemoteUrl) -> Result<Json<TileSets>> {
    let mut tilesets = Vec::new();
    for tms in TMS.iter() {
        let tms_path = format!("tileMatrixSets/{}", tms.id);
        let tms_url = url.join(&tms_path)?;
        let tms_link = Link::new(tms_url, TILING_SCHEME)
            .title("Tiling scheme definition")
            .mediatype(JSON);

        let self_path = format!("tiles/{}", tms.id);
        let self_url = url.join(&self_path)?;
        let self_link = Link::new(self_url, SELF)
            .title("Tileset definition")
            .mediatype(JSON);

        let tiles_url = tiles_template(&url.join(&format!("tiles/{}", tms.id))?);
        let tiles_link = Link::new(tiles_url, ITEM).mediatype(MVT).templated(true);

        let tileset = TileSetItem {
            title: Some(format!("Whole dataset in {}", tms.id)),
            data_type: DataType::Vector,
            crs: tms.crs.clone(),
            tile_matrix_set_uri: None,
            links: vec![self_link, tiles_link, tms_link],
        };

        tilesets.push(tileset);
    }

    let tile_sets = TileSets {
        tilesets,
        links: vec![],
    };

    Ok(Json(tile_sets))
}

/// Retrieve the vector tileset metadata for the whole dataset and the
/// specified tiling scheme (tile matrix set)
#[utoipa::path(get, path = "/tiles/{tileMatrixSetId}", tag = "Vector Tiles",
    params(
        (
            "tileMatrixSetId" = TileMatrixSetId, Path,
            description = "Identifier for a supported TileMatrixSet"
        )
    ),
    responses(
        (
            status = 200,
            description = "Description of the tileset", 
            body = TileSet
        ),
        (
            status = 500, description = "A server error occurred.", 
            body = Exception, example = json!(Exception::new_from_status(500))
        )
    )
)]
async fn tiles_tile_set(
    RemoteUrl(url): RemoteUrl,
    Path(tms_id): Path<TileMatrixSetId>,
) -> Result<(HeaderMap, Json<TileSet>)> {
    let mut headers = HeaderMap::new();

    // tms
    let Some(tms) = served(&tms_id) else {
        return Err(Exception::new_from_status(404)
            .detail(format!("Tile matrix set `{tms_id}` not found"))
            .into());
    };

    let tms_path = format!("../tileMatrixSets/{tms_id}");
    let tms_url = url.join(&tms_path)?;

    // links
    let self_link = Link::new(url.clone(), SELF).mediatype(JSON);

    let tms_link = Link::new(tms_url.clone(), TILING_SCHEME).mediatype(JSON);

    let tiles_url = tiles_template(&url.join(&tms_id.to_string())?);
    headers.insert(
        "Link-Template",
        format!("<{tiles_url}>; rel=\"{ITEM}\"; type=\"{MVT}\"; var-base=\"./vars/\"")
            .parse()
            .context("cannot parse link template")?,
    );
    let tiles_link = Link::new(tiles_url, ITEM).mediatype(MVT).templated(true);

    let tile_set = tile_set(
        tms_id.to_string(),
        tms,
        vec![self_link, tms_link, tiles_link],
    );

    Ok((headers, Json(tile_set)))
}

/// Retrieve a vector tile including one or more collections from the dataset.
#[utoipa::path(get,
    path = "/tiles/{tileMatrixSetId}/{tileMatrix}/{tileRow}/{tileCol}", 
    tag = "Vector Tiles",
    params(
        TileParams,
        TileQuery,
    ),
    responses(
        (
            status = 200,
            description = "A vector tile returned as a response.", 
            body = Vec<u8>
        ),
        (
            status = 500, description = "A server error occurred.", 
            body = Exception, example = json!(Exception::new_from_status(500))
        )
    )
)]
async fn tiles_tile(
    Path(params): Path<TileParams>,
    Qs(query): Qs<TileQuery>,
    State(state): State<AppState>,
) -> Result<impl IntoResponse> {
    // tile matrix set
    let tms_id = &params.tile_matrix_set_id;
    let Some(tms) = served(tms_id) else {
        return Err(Exception::new_from_status(404)
            .detail(format!("Tile matrix set `{tms_id}` not found"))
            .into());
    };

    // tile matrix
    let tm_id = &params.tile_matrix;
    let Some(tm) = tms.tile_matrices.iter().find(|tm| tm.id.as_str() == tm_id) else {
        return Err(Exception::new_from_status(404)
            .detail(format!(
                "No tile matrix with id `{tm_id}` in tile matrix set `{tms_id}`"
            ))
            .into());
    };

    // check bounds
    let row = params.tile_row;
    let col = params.tile_col;

    if u64::from(row) >= tm.matrix_height.get() || u64::from(col) >= tm.matrix_width.get() {
        return Err(Exception::new_from_status(404)
            .detail(format!("Tile row/col `{row}/{col}` out of bounds"))
            .into());
    }

    let tiles = state
        .drivers
        .tiles
        .tile(
            &query.collections,
            tms,
            &params.tile_matrix,
            params.tile_row,
            params.tile_col,
        )
        .await?;

    Ok(([(CONTENT_TYPE, MVT)], tiles))
}

/// Retrieve a list of available vector tilesets for the collection
#[utoipa::path(get, path = "/collections/{collectionId}/tiles", tag = "Vector Tiles",
    params(
        ("collectionId" = String, Path, description = "local identifier of a collection")
    ),
    responses(
        (
            status = 200,
            description = "List of available tilesets.", 
            body = TileSets
        ),
        (
            status = 404, description = "The collection does not exist.",
            body = Exception, example = json!(Exception::new_from_status(404))
        ),
        (
            status = 500, description = "A server error occurred.", 
            body = Exception, example = json!(Exception::new_from_status(500))
        )
    )
)]
async fn collection_tiles(
    State(state): State<AppState>,
    RemoteUrl(url): RemoteUrl,
    Path(collection_id): Path<String>,
) -> Result<Json<TileSets>> {
    state
        .drivers
        .collections
        .read_collection(&collection_id)
        .await?
        .ok_or(Error::NotFound)?;

    let mut tilesets = Vec::new();
    for tms in TMS.iter() {
        let tms_path = format!("../../tileMatrixSets/{}", tms.id);
        let tms_url = url.join(&tms_path)?;
        let tms_link = Link::new(tms_url, TILING_SCHEME)
            .title("Tiling scheme definition")
            .mediatype(JSON);

        let tileset_path = format!("tiles/{}", tms.id);
        let tileset_url = url.join(&tileset_path)?;
        let tileset_link = Link::new(tileset_url, SELF)
            .title("Tileset definition")
            .mediatype(JSON);

        let tiles_url = tiles_template(&url.join(&format!("tiles/{}", tms.id))?);
        let tiles_link = Link::new(tiles_url, ITEM).mediatype(MVT).templated(true);

        let tileset = TileSetItem {
            title: Some(collection_id.clone()),
            data_type: DataType::Vector,
            crs: tms.crs.clone(),
            tile_matrix_set_uri: None,
            links: vec![tileset_link, tiles_link, tms_link],
        };

        tilesets.push(tileset);
    }

    let tile_sets = TileSets {
        tilesets,
        links: vec![],
    };

    Ok(Json(tile_sets))
}

/// Retrieve the vector tileset metadata for a specific collection and the
/// specified tiling scheme (tile matrix set)
#[utoipa::path(get, path = "/collections/{collectionId}/tiles/{tileMatrixSetId}", tag = "Vector Tiles",
    params(
        ("collectionId" = String, Path, description = "local identifier of a collection"),
        (
            "tileMatrixSetId" = TileMatrixSetId, Path,
            description = "Identifier for a supported TileMatrixSet"
        ),
    ),
    responses(
        (
            status = 200,
            description = "Description of the tileset", 
            body = TileSet
        ),
        (
            status = 500, description = "A server error occurred.", 
            body = Exception, example = json!(Exception::new_from_status(500))
        )
    )
)]
async fn collection_tile_set(
    State(state): State<AppState>,
    RemoteUrl(url): RemoteUrl,
    Path((collection_id, tms_id)): Path<(String, TileMatrixSetId)>,
) -> Result<(HeaderMap, Json<TileSet>)> {
    let mut headers = HeaderMap::new();

    state
        .drivers
        .collections
        .read_collection(&collection_id)
        .await?
        .ok_or(Error::NotFound)?;

    // tms
    let Some(tms) = served(&tms_id) else {
        return Err(Exception::new_from_status(404)
            .detail(format!("Tile matrix set `{tms_id}` not found"))
            .into());
    };

    let tms_path = format!("../../../tileMatrixSets/{tms_id}");
    let tms_url = url.join(&tms_path)?;

    // links
    let self_url = url.join(&tms_id.to_string())?;
    let self_link = Link::new(&self_url, SELF).mediatype(JSON);

    let tms_link = Link::new(tms_url.clone(), TILING_SCHEME).mediatype(JSON);

    let tiles_url = tiles_template(&self_url);
    headers.insert(
        "Link-Template",
        format!("<{tiles_url}>; rel=\"{ITEM}\"; type=\"{MVT}\"; var-base=\"./vars/\"")
            .parse()
            .context("cannot parse link template")?,
    );
    let tiles_link = Link::new(tiles_url, ITEM).mediatype(MVT).templated(true);

    let tile_set = tile_set(collection_id, tms, vec![self_link, tms_link, tiles_link]);

    Ok((headers, Json(tile_set)))
}

/// Retrieve a vector tile from a collection.
#[utoipa::path(get,
    path = "/collections/{collectionId}/tiles/{tileMatrixSetId}/{tileMatrix}/{tileRow}/{tileCol}", 
    tag = "Vector Tiles",
    params(
        TileParams,
        TileQuery,
    ),
    responses(
        (
            status = 200,
            description = "A vector tile returned as a response.", 
            body = Vec<u8>
        ),
        (
            status = 500, description = "A server error occurred.", 
            body = Exception, example = json!(Exception::new_from_status(500))
        )
    )
)]
async fn collection_tile(
    Path(params): Path<CollectionTileParams>,
    Qs(mut query): Qs<TileQuery>,
    State(state): State<AppState>,
) -> Result<Response> {
    // tile matrix set
    let tms_id = &params.tile_params.tile_matrix_set_id;
    let Some(tms) = served(tms_id) else {
        return Err(Exception::new_from_status(404)
            .detail(format!("Tile matrix set `{tms_id}` not found"))
            .into());
    };

    // tile matrix
    let tm_id = &params.tile_params.tile_matrix;
    let Some(tm) = tms.tile_matrices.iter().find(|tm| tm.id.as_str() == tm_id) else {
        return Err(Exception::new_from_status(404)
            .detail(format!(
                "No tile matrix with id `{tm_id}` in tile matrix set `{tms_id}`"
            ))
            .into());
    };

    // check bounds
    let row = params.tile_params.tile_row;
    let col = params.tile_params.tile_col;

    if u64::from(row) >= tm.matrix_height.get() || u64::from(col) >= tm.matrix_width.get() {
        return Err(Exception::new_from_status(404)
            .detail(format!("Tile row/col `{row}/{col}` out of bounds"))
            .into());
    }

    let collections = if query.collections.is_empty() {
        vec![params.collection_id]
    } else {
        if !query.collections.contains(&params.collection_id) {
            query.collections.push(params.collection_id);
        }
        query.collections
    };

    let tiles = state
        .drivers
        .tiles
        .tile(
            &collections,
            tms,
            &params.tile_params.tile_matrix,
            params.tile_params.tile_row,
            params.tile_params.tile_col,
        )
        .await?;

    Ok(([(CONTENT_TYPE, MVT)], tiles).into_response())
}

/// The URI template of the tiles of the tileset at `tileset`. It keeps its
/// braces, which `Url::join` would encode.
fn tiles_template(tileset: &Url) -> String {
    format!("{tileset}/{{tileMatrix}}/{{tileRow}}/{{tileCol}}")
}

/// The vector tileset `title` in `tms`, with `links`.
fn tile_set(title: String, tms: &TileMatrixSet, links: Vec<Link>) -> TileSet {
    TileSet {
        title: Some(title),
        description: Default::default(),
        keywords: Default::default(),
        data_type: DataType::Vector,
        tile_matrix_set_uri: tms.uri.clone(),
        tile_matrix_set_limits: Default::default(),
        crs: tms.crs.clone(),
        epoch: Default::default(),
        links,
        layers: Default::default(),
        bounding_box: Default::default(),
        style: Default::default(),
        center_point: Default::default(),
        attribution: Default::default(),
        license: Default::default(),
        access_constraints: Default::default(),
        version: Default::default(),
        created: Default::default(),
        updated: Default::default(),
        point_of_contact: Default::default(),
        media_types: Default::default(),
    }
}

pub(crate) fn router(state: &AppState) -> OpenApiRouter<AppState> {
    let mut root = write_lock(&state.root);
    root.links.extend([Link::new("tiles", TILESETS_VECTOR)
        .title("List of available vector features tilesets for the dataset")
        .mediatype(JSON)]);

    write_lock(&state.conformance).extend(&CONFORMANCE);

    OpenApiRouter::new()
        .routes(routes!(tile_matrix_sets))
        .routes(routes!(tile_matrix_set))
        .routes(routes!(tiles))
        .routes(routes!(tiles_tile_set))
        .routes(routes!(tiles_tile))
        .routes(routes!(collection_tiles))
        .routes(routes!(collection_tile_set))
        .routes(routes!(collection_tile))
}
