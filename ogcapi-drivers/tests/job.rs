#[cfg(all(feature = "processes", feature = "postgres"))]
mod postgres {
    use std::collections::HashMap;

    use ogcapi_drivers::{JobHandler, JobOutcome, ProcessResult, postgres::Db};
    use ogcapi_types::common::Exception;
    use ogcapi_types::processes::{
        ExecuteResult, InlineOrRefData, InputValueNoObject, Output, Response, StatusCode,
        StatusInfo,
    };

    #[sqlx::test]
    async fn job_handling(pool: sqlx::PgPool) -> () {
        let db = Db { pool };

        let job = StatusInfo::new("test-job");

        // register
        let job_id = db.register(&job, Response::default()).await.unwrap();

        assert_eq!(job_id, job.job_id);

        // status
        db.status(&job.job_id).await.unwrap();

        // dismiss
        let info = db.dismiss(&job.job_id).await.unwrap();

        assert_eq!(info.unwrap().status, StatusCode::Dismissed);
    }

    #[sqlx::test]
    async fn job_result(pool: sqlx::PgPool) -> () {
        let db = Db { pool };

        let job = StatusInfo::new("test-job");

        assert!(matches!(
            db.results(&job.job_id).await.unwrap(),
            ProcessResult::NoSuchJob
        ));

        assert_eq!(
            db.register(&job, Response::Document).await.unwrap(),
            job.job_id
        );

        assert!(matches!(
            db.results(&job.job_id).await.unwrap(),
            ProcessResult::NotReady
        ));

        db.finish(
            &job.job_id,
            &StatusCode::Successful,
            Some("it is ready".to_string()),
            vec![],
            Some(JobOutcome::Process(HashMap::from([(
                "key1".to_string(),
                ExecuteResult {
                    output: Output {
                        format: None,
                        transmission_mode: Default::default(),
                    },
                    data: InlineOrRefData::InputValueNoObject(InputValueNoObject::String(
                        "foobar".into(),
                    )),
                },
            )]))),
        )
        .await
        .unwrap();

        assert!(matches!(
            db.results(&job.job_id).await.unwrap(),
            ProcessResult::Results {
                results: _,
                response_mode: Response::Document,
            }
        ));
    }

    #[sqlx::test]
    async fn job_status_list(pool: sqlx::PgPool) -> () {
        use ogcapi_types::common::Link;

        let db = Db { pool };

        let mut job = StatusInfo::new("test-job-status-list");
        job.status = StatusCode::Running;

        // register the job with running status and empty links
        assert_eq!(
            db.register(&job, Response::default()).await.unwrap(),
            job.job_id
        );

        // query the status list
        let list = db.status_list(0, 10).await.unwrap();

        // find our job in the returned list
        let found = list
            .into_iter()
            .find(|s| s.job_id == "test-job-status-list");

        assert!(found.is_some());
        let info = found.unwrap();
        assert_eq!(info.status, StatusCode::Running);
        assert_eq!(info.links, [] as [Link; 0]);
    }

    #[sqlx::test]
    async fn job_result_failed(pool: sqlx::PgPool) -> () {
        let db = Db { pool };

        let job = StatusInfo::new("test-job");

        let _ = db.register(&job, Response::Document).await.unwrap();

        db.finish(
            &job.job_id,
            &StatusCode::Failed,
            None,
            vec![],
            Some(JobOutcome::Failed(Exception::new_from_status(500))),
        )
        .await
        .unwrap();

        // a job that failed keeps its exception as its results
        assert!(matches!(
            db.results(&job.job_id).await.unwrap(),
            ProcessResult::Results {
                results: JobOutcome::Failed(exception),
                response_mode: Response::Document,
            } if exception.status == Some(500)
        ));
    }
}
