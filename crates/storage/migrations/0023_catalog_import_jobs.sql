ALTER TABLE grimoria.catalog_import_batches
    ADD COLUMN job_file_count integer CHECK (job_file_count BETWEEN 1 AND 128),
    ADD COLUMN job_available_at timestamptz CHECK (job_available_at IS NULL OR job_file_count IS NOT NULL),
    ADD COLUMN job_failures integer NOT NULL DEFAULT 0 CHECK (job_failures >= 0),
    ADD COLUMN job_http_status smallint CHECK (job_http_status IN (200, 409, 422, 503));

CREATE INDEX catalog_import_jobs_available ON grimoria.catalog_import_batches (job_available_at)
    WHERE job_available_at IS NOT NULL;
