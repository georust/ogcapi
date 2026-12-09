use ogcapi_types::tiles::TileMatrixSet;

use crate::{CollectionTransactions, TileTransactions, not_found};

use super::{Db, items_table};

#[async_trait::async_trait]
impl TileTransactions for Db {
    async fn tile(
        &self,
        collections: &[String],
        _tms: &TileMatrixSet,
        matrix: &str,
        row: u32,
        col: u32,
    ) -> anyhow::Result<Vec<u8>> {
        let zoom: i32 = matrix.parse().map_err(|_| not_found())?;

        let mut sql: Vec<String> = Vec::new();

        for collection_id in collections {
            // the id, valid as a table's, is valid as the layer's name too
            let Some(table) = items_table(collection_id) else {
                continue;
            };
            if let Some(collection) = self.read_collection(collection_id).await? {
                let storage_srid = self.storage_srid(&collection).await?;

                sql.push(format!(
                    r"
                    SELECT ST_AsMVT(mvtgeom, '{collection_id}', 4096, 'geom')
                    FROM (
                        SELECT
                            ST_AsMVTGeom(ST_Transform(ST_Force2D(geom), 3857), ST_TileEnvelope($1, $3, $2), 4096, 64, TRUE) AS geom,
                            '{collection_id}' as collection,
                            properties
                        FROM {table}
                        WHERE geom && ST_Transform(ST_TileEnvelope($1, $3, $2, margin => (64.0 / 4096)), {storage_srid})
                    ) AS mvtgeom
                    "
                ));
            }
        }

        // a tile of no collection selected is blank, one of collections none of
        // which exists none
        if collections.is_empty() {
            return Ok(Vec::new());
        }
        if sql.is_empty() {
            return Err(not_found());
        }

        let tiles: Vec<Vec<u8>> = sqlx::query_scalar(&sql.join(" UNION ALL "))
            .bind(zoom)
            .bind(row.cast_signed())
            .bind(col.cast_signed())
            .fetch_all(&self.pool)
            .await?;

        Ok(tiles.concat())
    }
}
