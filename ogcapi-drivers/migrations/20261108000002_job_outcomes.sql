-- a job keeps what it finished with by its kind: the results kept so far are
-- a process's
UPDATE meta.jobs SET results = jsonb_build_object('process', results) WHERE results IS NOT NULL;
