/// The columns of a feature's members beside its id, geometry and properties.
#[cfg(any(feature = "features", feature = "edr"))]
macro_rules! members {
    () => {
        "items.collection, items.links"
    };
}

#[cfg(feature = "common")]
mod collection;
#[cfg(feature = "edr")]
mod edr;
#[cfg(feature = "features")]
mod feature;
#[cfg(feature = "processes")]
mod job;
#[cfg(feature = "stac")]
mod stac;
#[cfg(feature = "styles")]
mod style;
#[cfg(feature = "tiles")]
mod tile;

#[cfg(any(feature = "features", feature = "edr", feature = "tiles"))]
use anyhow::Context;
use sqlx::{
    Postgres,
    migrate::MigrateDatabase,
    postgres::{PgConnectOptions, PgPool, PgPoolOptions},
};
use url::Url;

#[cfg(any(feature = "features", feature = "edr"))]
use ogcapi_types::common::Bbox;
#[cfg(any(feature = "features", feature = "edr", feature = "tiles"))]
use ogcapi_types::common::Collection;
#[cfg(feature = "features")]
use ogcapi_types::common::{Datetime, IntervalDatetime};

/// The columns of a feature's members.
#[cfg(all(any(feature = "features", feature = "edr"), not(feature = "stac")))]
const MEMBER_COLUMNS: &str = members!();

/// The columns of a feature's members: with STAC, those of an item too,
/// where its collection is a STAC collection: its assets, and its box where
/// it has a geometry and none stored.
#[cfg(all(any(feature = "features", feature = "edr"), feature = "stac"))]
const MEMBER_COLUMNS: &str = concat!(
    members!(),
    ", meta.collection -> 'stac_version' AS stac_version, \
    COALESCE(meta.collection -> 'stac_extensions', '[]'::jsonb) AS stac_extensions, \
    CASE WHEN meta.collection -> 'stac_version' IS NOT NULL \
        THEN items.assets END AS assets, \
    COALESCE(items.bbox, CASE WHEN items.geom IS NOT NULL \
        AND meta.collection -> 'stac_version' IS NOT NULL THEN array_to_json(ARRAY[ \
        st_xmin(st_transform(items.geom, 4326)::box2d), \
        st_ymin(st_transform(items.geom, 4326)::box2d), \
        st_xmax(st_transform(items.geom, 4326)::box2d), \
        st_ymax(st_transform(items.geom, 4326)::box2d) \
    ])::jsonb END) AS bbox"
);

/// The columns of a feature of `items`, joined to its collection `meta`, as
/// `row_to_json` makes a feature of them: its geometry in the system `$1`,
/// its properties those of the expression `properties`.
#[cfg(any(feature = "features", feature = "edr"))]
fn feature_columns(properties: &str) -> String {
    format!(
        "items.id, ST_AsGeoJSON(ST_Transform(items.geom, $1))::jsonb AS geometry, \
        ({properties}) AS properties, {MEMBER_COLUMNS}"
    )
}

#[derive(Debug, Clone)]
pub struct Db {
    pub pool: PgPool,
}

/// The table of a collection's items, `items."<id>"`, or `None` for an id
/// that no collection can have.
///
/// A collection's id goes into SQL as an identifier, and as a literal in its
/// table's definition and a tile's layer name, so an id holding a quote, a
/// backslash or a control character is refused, and so is one longer than the
/// 63 bytes of an identifier, which Postgres would cut short, giving two ids
/// one table.
#[cfg(feature = "common")]
fn items_table(collection_id: &str) -> Option<String> {
    let valid = !collection_id.is_empty()
        && collection_id.len() <= 63
        && !collection_id
            .chars()
            .any(|c| c.is_control() || matches!(c, '"' | '\'' | '\\'));

    valid.then(|| format!(r#"items."{collection_id}""#))
}

/// The envelopes of a box's horizontal extent in `srid`: two for longitudes
/// across the antimeridian (its west east of its east) where `srid` is
/// geographic (4326, 4979).
#[cfg(any(feature = "features", feature = "edr"))]
fn envelopes(bbox: &Bbox, srid: i32) -> Vec<String> {
    let [west, south, east, north] = match *bbox {
        Bbox::Bbox2D(bbox) => bbox,
        Bbox::Bbox3D([west, south, _, east, north, _]) => [west, south, east, north],
    };
    let envelope =
        |west: f64, east: f64| format!("ST_MakeEnvelope({west}, {south}, {east}, {north}, {srid})");
    if west > east && matches!(srid, 4326 | 4979) {
        vec![envelope(west, 180.0), envelope(-180.0, east)]
    } else {
        vec![envelope(west, east)]
    }
}

/// The condition that a feature's `datetime`, or its `start_datetime` to
/// `end_datetime`, meets `datetime`, both included, an open end of either
/// unbounded; a feature without a time meets any.
#[cfg(feature = "features")]
fn datetime_condition(datetime: &Datetime) -> String {
    // an instant as chrono writes it, `2026-10-30 12:00:00.5 UTC`
    let instant = |at: &dyn std::fmt::Display| format!("CAST('{at}' AS timestamptz)");
    let (from, to) = match datetime {
        Datetime::Datetime(at) => (instant(at), instant(at)),
        Datetime::Interval { from, to } => {
            let end = |end: &IntervalDatetime, open: &str| match end {
                IntervalDatetime::Datetime(at) => instant(at),
                IntervalDatetime::Open => format!("'{open}'::timestamptz"),
            };
            (end(from, "-infinity"), end(to, "infinity"))
        }
    };
    // the instant of a property, null where it holds none
    let property = |name: &str| {
        format!(
            "(CASE WHEN pg_input_is_valid(properties->>'{name}', 'timestamptz') \
            THEN (properties->>'{name}')::timestamptz END)"
        )
    };
    let (at, start, end) = (
        property("datetime"),
        property("start_datetime"),
        property("end_datetime"),
    );
    format!(
        r"
        (
            CASE
                WHEN {at} IS NOT NULL THEN {at} BETWEEN {from} AND {to}
                WHEN {start} IS NOT NULL OR {end} IS NOT NULL THEN
                    coalesce({start} <= {to}, TRUE) AND coalesce({end} >= {from}, TRUE)
                ELSE TRUE
            END
        )
        "
    )
}

impl Db {
    /// The SRID of a collection's geometries: its `storageCrs`'s, else its
    /// column's.
    #[cfg(any(feature = "features", feature = "edr", feature = "tiles"))]
    async fn storage_srid(&self, collection: &Collection) -> anyhow::Result<i32> {
        match &collection.storage_crs {
            Some(crs) => crs.as_srid().context("cannot determine SRID"),
            None => Ok(sqlx::query_scalar("SELECT Find_SRID('items', $1, 'geom')")
                .bind(&collection.id)
                .fetch_one(&self.pool)
                .await?),
        }
    }

    /// Create driver from env `DATABASE_URL` or else `PGUSER` and friends
    pub async fn new() -> Result<Self, sqlx::Error> {
        let pool = if let Ok(url) = std::env::var("DATABASE_URL") {
            PgPoolOptions::new()
                .max_connections(8)
                .connect(&url)
                .await?
        } else {
            PgPoolOptions::new()
                .max_connections(8)
                .connect_with(PgConnectOptions::new())
                .await?
        };

        Ok(Db { pool })
    }

    /// Setup database driver from url
    pub async fn setup(url: &Url) -> Result<Self, sqlx::Error> {
        // Create database if not exists
        if !Postgres::database_exists(url.as_str()).await? {
            Postgres::create_database(url.as_str()).await?;
        }

        // Create pool
        let pool = PgPoolOptions::new()
            .max_connections(8)
            .connect(url.as_str())
            .await?;

        // Run embedded migrations
        sqlx::migrate!().run(&pool).await?;

        Ok(Db { pool })
    }
}
