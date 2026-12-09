use sqlx::types::Json;

use ogcapi_types::common::{Collection, Collections, Crs, Exception, Query};

use crate::{CollectionTransactions, not_found};

use super::{Db, items_table};

const COLLECTION: &str = r"
CASE
    WHEN (
        collection #> '{{extent,spatial}}' IS NULL 
        AND ST_EstimatedExtent('items', collection ->> 'id', 'geom') IS NOT NULL
    )
    THEN collection || (SELECT
        jsonb_build_object('extent',
        jsonb_build_object('spatial',
        jsonb_build_object(
            'bbox',
            (
                WITH extent AS (
                    SELECT ST_EstimatedExtent('items', collection ->> 'id', 'geom') AS e
                )
                SELECT ARRAY[ARRAY[ST_XMin(e), ST_YMin(e), ST_XMax(e), ST_YMax(e)]]
                FROM extent
            ),
            'crs',
            collection -> 'storageCrs'
        )))
    )
    ELSE collection
END
";

/// A creation's error, a conflict where a collection of the id exists: its
/// table (`duplicate_table`) or its description (a unique violation).
fn existing(error: sqlx::Error, id: &str) -> anyhow::Error {
    let exists = error.as_database_error().is_some_and(|error| {
        error.is_unique_violation() || error.code().as_deref() == Some("42P07")
    });
    if exists {
        Exception::new_from_status(409)
            .detail(format!("a collection `{id}` exists"))
            .into()
    } else {
        error.into()
    }
}

#[async_trait::async_trait]
impl CollectionTransactions for Db {
    async fn create_collection(&self, collection: &Collection) -> anyhow::Result<String> {
        let srid = collection
            .storage_crs
            .as_ref()
            .map_or_else(|| Crs::default2d().as_srid(), Crs::as_srid)
            .ok_or_else(|| {
                Exception::new_from_status(400)
                    .detail("the collection's storage system has no SRID")
            })?;

        let table = items_table(&collection.id).ok_or_else(|| {
            Exception::new_from_status(400).detail(
                "a collection id holds no quote, backslash or control character \
                and at most 63 bytes",
            )
        })?;

        let mut tx = self.pool.begin().await?;

        sqlx::query(&format!(
            r"
            CREATE TABLE {table} (
                id text PRIMARY KEY DEFAULT gen_random_uuid()::text,
                collection text REFERENCES meta.collections(id) DEFAULT '{0}',
                properties jsonb,
                geom geometry(GEOMETRY, {srid}),
                links jsonb NOT NULL DEFAULT '[]'::jsonb,
                assets jsonb NOT NULL DEFAULT '{{}}'::jsonb,
                bbox jsonb
            )
            ",
            collection.id
        ))
        .execute(&mut *tx)
        .await
        .map_err(|error| existing(error, &collection.id))?;

        for index in ["btree (collection)", "gin (properties)", "gist (geom)"] {
            sqlx::query(&format!("CREATE INDEX ON {table} USING {index}"))
                .execute(&mut *tx)
                .await?;
        }

        sqlx::query("INSERT INTO meta.collections ( id, collection ) VALUES ( $1, $2 )")
            .bind(&collection.id)
            .bind(Json(collection))
            .execute(&mut *tx)
            .await
            .map_err(|error| existing(error, &collection.id))?;

        tx.commit().await?;

        Ok(collection.id.clone())
    }

    async fn read_collection(&self, id: &str) -> anyhow::Result<Option<Collection>> {
        // TODO: cache
        let collection: Option<Json<Collection>> = sqlx::query_scalar(&format!(
            r#"
            SELECT {COLLECTION} AS "collection!"
            FROM meta.collections
            WHERE id = $1
            "#,
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(collection.map(|c| c.0))
    }

    async fn update_collection(&self, collection: &Collection) -> anyhow::Result<()> {
        let updated = sqlx::query("UPDATE meta.collections SET collection = $2 WHERE id = $1")
            .bind(&collection.id)
            .bind(Json(collection))
            .execute(&self.pool)
            .await?;

        if updated.rows_affected() == 0 {
            return Err(not_found());
        }

        Ok(())
    }

    async fn delete_collection(&self, id: &str) -> anyhow::Result<()> {
        let Some(table) = items_table(id) else {
            return Err(not_found());
        };

        let mut tx = self.pool.begin().await?;

        sqlx::query(&format!("DROP TABLE IF EXISTS {table}"))
            .execute(&mut *tx)
            .await?;

        let deleted = sqlx::query("DELETE FROM meta.collections WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;

        if deleted.rows_affected() == 0 {
            return Err(not_found());
        }

        tx.commit().await?;

        Ok(())
    }

    async fn list_collections(&self, _query: &Query) -> anyhow::Result<Collections> {
        let where_clause =
            cfg!(feature = "stac").then_some(r"WHERE collection ->> 'type' = 'Collection'");
        let collections: Option<Json<Vec<Collection>>> = sqlx::query_scalar(&format!(
            "SELECT array_to_json(array_agg({COLLECTION})) FROM meta.collections {}",
            where_clause.unwrap_or_default()
        ))
        .fetch_one(&self.pool)
        .await?;

        let collections = collections.map_or_default(|c| c.0);
        let mut collections = Collections::new(collections);
        collections.number_matched = collections.number_returned;

        Ok(collections)
    }
}
