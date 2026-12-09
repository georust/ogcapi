use ogcapi_types::{
    common::{Exception, Link},
    processes::{Response, StatusCode, StatusInfo},
};
use sqlx::types::Json;

use crate::{JobHandler, JobOutcome, ProcessResult, not_found};

use super::Db;

/// The refusal of a limit or an offset beyond what a store counts.
fn no_such_page(_: std::num::TryFromIntError) -> Exception {
    Exception::new_from_status(400).detail("no page is that large or that far")
}

/// A job's status as `StatusInfo` reads it, `links` always a list.
const STATUS: &str = "json_object(
    'process_id': process_id,
    'job_id': job_id,
    'status': status,
    'message': message,
    'created': created,
    'finished': finished,
    'updated': updated,
    'progress': progress,
    'links': COALESCE(links, '[]'::jsonb)
)";

#[async_trait::async_trait]
impl JobHandler for Db {
    async fn register(&self, job: &StatusInfo, response_mode: Response) -> anyhow::Result<String> {
        let (id,): (String,) = sqlx::query_as(
            r"
            INSERT INTO meta.jobs(
                job_id,
                process_id,
                status,
                created,
                updated,
                links,
                progress,
                message,
                response
            )
            VALUES (
                CASE WHEN(($1 ->> 'jobID') <> '') THEN $1 ->> 'jobID' ELSE gen_random_uuid()::text END,
                $1 ->> 'processID',
                $1 -> 'status',
                NOW(),
                NOW(),
                $1 -> 'links',
                COALESCE(($1 ->> 'progress')::smallint, 0),
                COALESCE($1 ->> 'message', ''),
                ($2 #>> '{}')::response_type
            )
            RETURNING job_id
            ",
        )
        .bind(sqlx::types::Json(job))
        .bind(sqlx::types::Json(response_mode))
        .fetch_one(&self.pool)
        .await?;
        Ok(id)
    }

    async fn update(&self, job: &StatusInfo) -> anyhow::Result<()> {
        let updated = sqlx::query(
            r#"
            UPDATE meta.jobs
            SET status = $1 -> 'status',
                message = $1 ->> 'message',
                updated = NOW(),
                progress = ($1 -> 'progress')::smallint,
                links = $1 -> 'links'
            WHERE job_id = $1 ->> 'jobID'
                AND status <@ '["accepted", "running"]'::jsonb
            "#,
        )
        .bind(sqlx::types::Json(job))
        .execute(&self.pool)
        .await?;
        // a job dismissed meanwhile stays dismissed
        if updated.rows_affected() == 0 && self.status(&job.job_id).await?.is_none() {
            return Err(not_found());
        }
        Ok(())
    }

    async fn finish(
        &self,
        job_id: &str,
        status: &StatusCode,
        message: Option<String>,
        links: Vec<Link>,
        outcome: Option<JobOutcome>,
    ) -> anyhow::Result<()> {
        sqlx::query(
            r#"
            UPDATE meta.jobs
            SET status = $2,
                message = COALESCE($3, ''),
                links = $4,
                results = $5,
                finished = NOW(),
                updated = NOW(),
                progress = 100
            WHERE job_id = $1 AND status <@ '["accepted", "running"]'::jsonb
            "#,
        )
        .bind(job_id)
        .bind(Json(status))
        .bind(message)
        .bind(Json(links))
        .bind(outcome.map(Json))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn status_list(&self, offset: usize, limit: usize) -> anyhow::Result<Vec<StatusInfo>> {
        let status_list: Vec<sqlx::types::Json<StatusInfo>> = sqlx::query_scalar(&format!(
            r#"
            SELECT {STATUS} as "status_info!"
            FROM meta.jobs
            ORDER BY created DESC
            OFFSET $1
            LIMIT $2
            "#
        ))
        .bind(i64::try_from(offset).map_err(no_such_page)?)
        .bind(i64::try_from(limit).map_err(no_such_page)?)
        .fetch_all(&self.pool)
        .await?;

        Ok(status_list.into_iter().map(|s| s.0).collect())
    }

    async fn status(&self, id: &str) -> anyhow::Result<Option<StatusInfo>> {
        let status: Option<sqlx::types::Json<StatusInfo>> = sqlx::query_scalar(&format!(
            r#"
            SELECT {STATUS} as "status_info!"
            FROM meta.jobs
            WHERE job_id = $1
            "#
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(status.map(|s| s.0))
    }

    async fn dismiss(&self, id: &str) -> anyhow::Result<Option<StatusInfo>> {
        let status: Option<sqlx::types::Json<StatusInfo>> = sqlx::query_scalar(&format!(
            r#"
            UPDATE meta.jobs
            SET status = $2,
                message = 'Job dismissed'
            WHERE job_id = $1 AND status <@ '["accepted", "running"]'::jsonb
            RETURNING {STATUS} as "status_info!"
            "#
        ))
        .bind(id)
        .bind(sqlx::types::Json(StatusCode::Dismissed))
        .fetch_optional(&self.pool)
        .await?;

        Ok(status.map(|s| s.0))
    }

    async fn results(&self, id: &str) -> anyhow::Result<ProcessResult> {
        let results: Option<(Option<Json<JobOutcome>>, Json<Response>)> = sqlx::query_as(
            r"
            SELECT results, to_jsonb(response)
            FROM meta.jobs
            WHERE job_id = $1
            ",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(match results {
            None => ProcessResult::NoSuchJob,
            Some((None, _)) => ProcessResult::NotReady,
            Some((Some(Json(results)), Json(response_mode))) => ProcessResult::Results {
                results,
                response_mode,
            },
        })
    }
}
