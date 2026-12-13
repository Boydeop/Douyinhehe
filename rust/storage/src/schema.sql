
            CREATE TABLE IF NOT EXISTS sources (
                id INTEGER PRIMARY KEY, url TEXT NOT NULL UNIQUE, creator TEXT NOT NULL,
                evidence TEXT NOT NULL, commercial INTEGER NOT NULL, derivative INTEGER NOT NULL,
                platforms TEXT NOT NULL, niche TEXT NOT NULL DEFAULT '',
                score REAL NOT NULL DEFAULT 0, file_path TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL,
                expires_on TEXT NOT NULL DEFAULT '', evidence_file TEXT NOT NULL DEFAULT '',
                evidence_sha256 TEXT NOT NULL DEFAULT ''
            );
            CREATE TABLE IF NOT EXISTS products (
                id INTEGER PRIMARY KEY, name TEXT NOT NULL, niche TEXT NOT NULL,
                affiliate_url TEXT NOT NULL, campaign TEXT NOT NULL DEFAULT '',
                clicks INTEGER NOT NULL DEFAULT 0, orders INTEGER NOT NULL DEFAULT 0,
                revenue REAL NOT NULL DEFAULT 0, created_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS publications (
                id INTEGER PRIMARY KEY, source_id INTEGER, platform TEXT NOT NULL,
                scheduled_for TEXT NOT NULL, provider_id TEXT NOT NULL,
                status TEXT NOT NULL, created_at TEXT NOT NULL,
                FOREIGN KEY(source_id) REFERENCES sources(id)
            );
            CREATE TABLE IF NOT EXISTS render_jobs (
                id INTEGER PRIMARY KEY, job_key TEXT NOT NULL UNIQUE,
                status TEXT NOT NULL CHECK(status IN ('pending','running','done','failed')),
                payload TEXT NOT NULL, result_path TEXT NOT NULL DEFAULT '',
                error TEXT NOT NULL DEFAULT '', attempts INTEGER NOT NULL DEFAULT 0,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS translation_cache (
                cache_key TEXT PRIMARY KEY, text TEXT NOT NULL, created_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS render_jobs_status_id ON render_jobs(status,id);
            CREATE INDEX IF NOT EXISTS sources_downloaded_id ON sources(id DESC) WHERE file_path<>'';
            CREATE TABLE IF NOT EXISTS publishing_submissions (
                id TEXT PRIMARY KEY, request_key TEXT NOT NULL UNIQUE,
                status TEXT NOT NULL, request_json TEXT NOT NULL,
                receipt_json TEXT NOT NULL DEFAULT '{}', error TEXT NOT NULL DEFAULT '',
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS submissions_status_updated ON publishing_submissions(status,updated_at DESC,id DESC);
            CREATE INDEX IF NOT EXISTS submissions_updated ON publishing_submissions(updated_at DESC,id DESC);
