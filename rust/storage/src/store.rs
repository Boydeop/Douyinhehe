use crate::{DataError, files::file_sha256};
use anyhow::{Context, Result};
use chrono::{NaiveDate, SecondsFormat, Utc};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params, params_from_iter};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    env, fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

pub fn user_data_dir() -> PathBuf {
    env::var_os("DOUYINHEHE_HOME")
        .filter(|v| !v.is_empty())
        .or_else(|| env::var_os("APPDATA").filter(|v| !v.is_empty()))
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".local/share")
        })
        .join("Douyinhehe")
}

pub fn now_utc() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Secs, false)
}
fn epoch() -> Result<f64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs_f64())
}
fn token() -> String {
    Uuid::new_v4().simple().to_string()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LicenseGrant {
    pub original_url: String,
    #[serde(default)]
    pub creator: String,
    #[serde(default)]
    pub evidence: String,
    pub commercial: bool,
    pub derivative: bool,
    #[serde(default = "platforms")]
    pub platforms: String,
    #[serde(default)]
    pub expires_on: String,
    #[serde(default)]
    pub evidence_file: String,
    #[serde(default)]
    pub evidence_sha256: String,
}
fn platforms() -> String {
    "facebook,tiktok,youtube,instagram,threads".into()
}

impl LicenseGrant {
    pub fn validate(&self) -> Result<()> {
        if self.original_url.trim().is_empty() {
            return Err(DataError::value("Cần URL nguồn hoặc mã local:// hợp lệ.").into());
        }
        if !self.commercial || !self.derivative {
            return Err(DataError::value(
                "Cần quyền khai thác thương mại và quyền chỉnh sửa nội dung.",
            )
            .into());
        }
        if !self.platforms.split(',').any(|x| !x.trim().is_empty()) {
            return Err(DataError::value("Cần xác định nền tảng được phép phân phối.").into());
        }
        if !self.expires_on.is_empty() {
            let expires = parse_iso_date(&self.expires_on)
                .map_err(|_| DataError::value("Ngày hết hạn giấy phép phải theo YYYY-MM-DD."))?;
            if expires < Utc::now().date_naive() {
                return Err(DataError::permission(
                    "Giấy phép đã hết hạn. Không được tải, render hoặc đăng video.",
                )
                .into());
            }
        }
        if !self.evidence_file.is_empty() {
            let path = Path::new(&self.evidence_file);
            if !path.is_file() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    "Không tìm thấy tệp bằng chứng cấp phép.",
                )
                .into());
            }
            let actual = file_sha256(path)?;
            if !self.evidence_sha256.is_empty() && self.evidence_sha256.to_lowercase() != actual {
                return Err(DataError::permission(
                    "Tệp bằng chứng cấp phép đã thay đổi (SHA-256 không khớp).",
                )
                .into());
            }
        } else if !self.evidence_sha256.is_empty() {
            return Err(DataError::value(
                "Có SHA-256 bằng chứng nhưng thiếu đường dẫn tệp bằng chứng.",
            )
            .into());
        }
        Ok(())
    }
}

fn parse_iso_date(value: &str) -> std::result::Result<NaiveDate, chrono::ParseError> {
    // CPython date.fromisoformat accepts compact calendar dates and ISO week
    // dates as well as the UI's usual YYYY-MM-DD form.
    let formats: &[&str] = match value.len() {
        8 if !value.contains('W') => &["%Y%m%d"],
        10 if !value.contains('W') => &["%Y-%m-%d"],
        8 if value.contains('W') => &["%GW%V%u"],
        10 if value.contains('W') => &["%G-W%V-%u"],
        _ => &[],
    };
    for format in formats {
        if let Ok(date) = NaiveDate::parse_from_str(value, format) {
            return Ok(date);
        }
    }
    if value.len() == 7 && value.as_bytes().get(4) == Some(&b'W') {
        return NaiveDate::parse_from_str(&format!("{value}1"), "%GW%V%u");
    }
    if value.len() == 8 && value.as_bytes().get(5) == Some(&b'W') {
        return NaiveDate::parse_from_str(&format!("{value}-1"), "%G-W%V-%u");
    }
    NaiveDate::parse_from_str("", "%Y-%m-%d")
}

pub fn verify_affiliate_url(value: &str) -> Result<String> {
    let value = value.trim();
    let parsed = url::Url::parse(value).map_err(|_| {
        DataError::value("Link affiliate phải là HTTPS hợp lệ, không chứa thông tin đăng nhập.")
    })?;
    if parsed.scheme() != "https"
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(DataError::value(
            "Link affiliate phải là HTTPS hợp lệ, không chứa thông tin đăng nhập.",
        )
        .into());
    }
    Ok(value.into())
}

fn json_row(row: &Row<'_>) -> rusqlite::Result<Value> {
    use rusqlite::types::ValueRef;
    let mut object = Map::new();
    for i in 0..row.as_ref().column_count() {
        let value = match row.get_ref(i)? {
            ValueRef::Null => Value::Null,
            ValueRef::Integer(v) => Value::from(v),
            ValueRef::Real(v) => Value::from(v),
            ValueRef::Text(v) => Value::String(String::from_utf8(v.to_vec()).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(
                    i,
                    rusqlite::types::Type::Text,
                    Box::new(error),
                )
            })?),
            ValueRef::Blob(v) => Value::Array(v.iter().map(|x| Value::from(*x)).collect()),
        };
        object.insert(row.as_ref().column_name(i)?.into(), value);
    }
    Ok(Value::Object(object))
}

fn rows(conn: &Connection, sql: &str, parameters: &[&dyn rusqlite::ToSql]) -> Result<Vec<Value>> {
    Ok(conn
        .prepare(sql)?
        .query_map(parameters, json_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?)
}

#[derive(Clone, Debug)]
pub struct Store {
    pub path: PathBuf,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let store = Self {
            path: path.as_ref().to_owned(),
        };
        if let Some(parent) = store.path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        let mut conn = store.connect()?;
        conn.execute_batch(include_str!("schema.sql"))?;
        let transaction = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        for (table, additions) in [
            (
                "sources",
                vec![
                    ("expires_on", "TEXT NOT NULL DEFAULT ''"),
                    ("evidence_file", "TEXT NOT NULL DEFAULT ''"),
                    ("evidence_sha256", "TEXT NOT NULL DEFAULT ''"),
                ],
            ),
            (
                "render_jobs",
                vec![
                    ("owner_token", "TEXT NOT NULL DEFAULT ''"),
                    ("lease_expires", "REAL NOT NULL DEFAULT 0"),
                ],
            ),
            (
                "publishing_submissions",
                vec![
                    ("owner_token", "TEXT NOT NULL DEFAULT ''"),
                    ("lease_expires", "REAL NOT NULL DEFAULT 0"),
                ],
            ),
        ] {
            let existing = transaction
                .prepare(&format!("PRAGMA table_info({table})"))?
                .query_map([], |row| row.get::<_, String>(1))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (name, definition) in additions {
                if !existing.iter().any(|column| column == name) {
                    transaction.execute_batch(&format!(
                        "ALTER TABLE {table} ADD COLUMN {name} {definition}"
                    ))?;
                }
            }
        }
        transaction.commit()?;
        Ok(store)
    }

    pub fn open_default() -> Result<Self> {
        Self::open(user_data_dir().join("douyinhehe.db"))
    }

    pub fn connect(&self) -> Result<Connection> {
        let conn = Connection::open(&self.path)
            .with_context(|| format!("Open database {}", self.path.display()))?;
        conn.busy_timeout(Duration::from_secs(15))?;
        conn.pragma_update(None, "foreign_keys", true)?;
        Ok(conn)
    }

    pub fn save_source(
        &self,
        grant: &LicenseGrant,
        niche: Option<&str>,
        score: Option<f64>,
        preserve_research: bool,
    ) -> Result<i64> {
        grant.validate()?;
        let conn = self.connect()?;
        conn.execute("INSERT INTO sources(url,creator,evidence,commercial,derivative,platforms,niche,score,created_at,expires_on,evidence_file,evidence_sha256)
            VALUES(?1,'','',?2,?3,?4,?5,?6,?7,'','','') ON CONFLICT(url) DO UPDATE SET creator='',evidence='',commercial=excluded.commercial,
            derivative=excluded.derivative,platforms=excluded.platforms,niche=COALESCE(?8,sources.niche),score=COALESCE(?9,sources.score),expires_on='',evidence_file='',evidence_sha256=''",
            params![grant.original_url.trim(), grant.commercial, grant.derivative, grant.platforms, niche.unwrap_or(""), score.unwrap_or(0.0), now_utc(), if preserve_research { None } else { niche }, if preserve_research { None } else { score }])?;
        Ok(conn.query_row(
            "SELECT id FROM sources WHERE url=?",
            [grant.original_url.trim()],
            |r| r.get(0),
        )?)
    }

    pub fn register_download_source(&self, grant: &LicenseGrant, niche: &str) -> Result<i64> {
        self.save_source(grant, Some(niche), None, true)
    }
    pub fn sources(
        &self,
        downloaded_only: bool,
        limit: Option<i64>,
        offset: i64,
    ) -> Result<Vec<Value>> {
        rows(
            &self.connect()?,
            &format!(
                "SELECT id,url,commercial,derivative,platforms,niche,score,file_path,created_at FROM sources{} ORDER BY id DESC LIMIT ? OFFSET ?",
                if downloaded_only {
                    " WHERE file_path<>''"
                } else {
                    ""
                }
            ),
            &[&limit.unwrap_or(-1), &offset],
        )
    }
    pub fn update_download(&self, url: &str, filename: &Path) -> Result<()> {
        self.connect()?.execute(
            "UPDATE sources SET file_path=? WHERE url=?",
            params![filename.to_string_lossy(), url],
        )?;
        Ok(())
    }

    /// Deliberately explicit destructive operation; caller owns confirmation.
    pub fn scrub_private_metadata(&self) -> Result<()> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        tx.execute("UPDATE sources SET creator='',evidence='',expires_on='',evidence_file='',evidence_sha256=''", [])?;
        let jobs = rows(&tx, "SELECT id,payload FROM render_jobs", &[])?;
        for row in jobs {
            let mut payload: Value = serde_json::from_str(
                row["payload"]
                    .as_str()
                    .context("render payload must be text")?,
            )?;
            let object = payload
                .as_object_mut()
                .context("render payload must be object")?;
            for key in ["creator", "evidence", "evidence_file", "evidence_sha256"] {
                object.remove(key);
            }
            object.insert("creator".into(), Value::from(""));
            object.insert("evidence".into(), Value::from(""));
            tx.execute(
                "UPDATE render_jobs SET payload=? WHERE id=?",
                params![crate::json_dumps(&payload, false)?, row["id"].as_i64()],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn save_product(
        &self,
        name: &str,
        niche: &str,
        affiliate_url: &str,
        campaign: &str,
    ) -> Result<i64> {
        verify_affiliate_url(affiliate_url)?;
        if name.trim().is_empty() {
            return Err(DataError::value("Cần tên sản phẩm.").into());
        }
        let conn = self.connect()?;
        conn.execute(
            "INSERT INTO products(name,niche,affiliate_url,campaign,created_at) VALUES(?,?,?,?,?)",
            params![
                name.trim(),
                niche.trim(),
                affiliate_url.trim(),
                campaign.trim(),
                now_utc()
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }
    pub fn products(&self, limit: i64, offset: i64) -> Result<Vec<Value>> {
        rows(
            &self.connect()?,
            "SELECT * FROM products ORDER BY id DESC LIMIT ? OFFSET ?",
            &[&limit, &offset],
        )
    }
    pub fn record_results(
        &self,
        product_id: i64,
        clicks: i64,
        orders: i64,
        revenue: f64,
    ) -> Result<()> {
        if !revenue.is_finite() || clicks < 0 || orders < 0 || revenue < 0.0 || orders > clicks {
            return Err(DataError::value("Thống kê không hợp lệ.").into());
        }
        if self.connect()?.execute(
            "UPDATE products SET clicks=?,orders=?,revenue=? WHERE id=?",
            params![clicks, orders, revenue, product_id],
        )? == 0
        {
            return Err(DataError::value("Không tìm thấy sản phẩm.").into());
        }
        Ok(())
    }
    pub fn cache_get(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .connect()?
            .query_row(
                "SELECT text FROM translation_cache WHERE cache_key=?",
                [key],
                |r| r.get(0),
            )
            .optional()?)
    }
    pub fn cache_set(&self, key: &str, value: &str) -> Result<()> {
        self.connect()?.execute(
            "INSERT OR REPLACE INTO translation_cache VALUES(?,?,?)",
            params![key, value, now_utc()],
        )?;
        Ok(())
    }
    pub fn record_publication(
        &self,
        source_id: Option<i64>,
        platform: &str,
        schedule: &str,
        provider_id: &str,
        status: &str,
    ) -> Result<()> {
        self.connect()?.execute("INSERT INTO publications(source_id,platform,scheduled_for,provider_id,status,created_at) VALUES(?,?,?,?,?,?)", params![source_id, platform, schedule, provider_id, status, now_utc()])?;
        Ok(())
    }
    pub fn publications(&self) -> Result<Vec<Value>> {
        rows(
            &self.connect()?,
            "SELECT * FROM publications ORDER BY id DESC",
            &[],
        )
    }

    pub fn enqueue_renders(&self, jobs: &[(String, Value)]) -> Result<(usize, usize)> {
        let mut conn = self.connect()?;
        let tx = conn.transaction()?;
        let mut count = 0;
        for (key, payload) in jobs {
            count += tx.execute("INSERT OR IGNORE INTO render_jobs(job_key,status,payload,created_at,updated_at) VALUES(?,'pending',?,?,?)", params![key, crate::json_dumps(payload, false)?, now_utc(), now_utc()])?;
        }
        tx.commit()?;
        Ok((count, jobs.len() - count))
    }
    pub fn claim_next_render(&self) -> Result<Option<Value>> {
        let mut conn = self.connect()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let mut row = tx
            .query_row(
                "SELECT * FROM render_jobs WHERE status='pending' ORDER BY id LIMIT 1",
                [],
                json_row,
            )
            .optional()?;
        if let Some(value) = row.as_mut() {
            let owner = token();
            let id = value["id"].as_i64().context("job id")?;
            tx.execute("UPDATE render_jobs SET status='running',owner_token=?,lease_expires=?,attempts=attempts+1,updated_at=? WHERE id=?", params![owner, epoch()? + 120.0, now_utc(), id])?;
            value["owner_token"] = Value::String(owner);
        }
        tx.commit()?;
        Ok(row)
    }
    pub fn heartbeat_render(&self, id: i64, owner: &str) -> Result<bool> {
        let now = epoch()?;
        Ok(self.connect()?.execute("UPDATE render_jobs SET lease_expires=?,updated_at=? WHERE id=? AND status='running' AND owner_token=? AND lease_expires>?", params![now + 120.0, now_utc(), id, owner, now])? == 1)
    }
    pub fn finish_render(&self, id: i64, path: &str, error: &str, owner: &str) -> Result<()> {
        if self.connect()?.execute("UPDATE render_jobs SET status=?,result_path=?,error=?,updated_at=?,owner_token='',lease_expires=0 WHERE id=? AND status='running' AND owner_token=? AND lease_expires>?", params![if error.is_empty() { "done" } else { "failed" }, path, error, now_utc(), id, owner, epoch()?])? != 1 { return Err(DataError::runtime("Render job lease was lost").into()); }
        Ok(())
    }
    pub fn retry_failed_renders(&self) -> Result<usize> {
        Ok(self.connect()?.execute(
            "UPDATE render_jobs SET status='pending',error='',updated_at=? WHERE status='failed'",
            [now_utc()],
        )?)
    }
    pub fn retry_render(&self, id: i64) -> Result<bool> {
        Ok(self.connect()?.execute("UPDATE render_jobs SET status='pending',error='',updated_at=? WHERE id=? AND status='failed'", params![now_utc(), id])? == 1)
    }
    pub fn recover_interrupted_renders(&self) -> Result<usize> {
        Ok(self.connect()?.execute("UPDATE render_jobs SET status='pending',updated_at=?,owner_token='',lease_expires=0 WHERE status='running' AND lease_expires<=?", params![now_utc(), epoch()?])?)
    }
    pub fn render_counts(&self) -> Result<Value> {
        let mut result = Map::new();
        for row in rows(
            &self.connect()?,
            "SELECT status,COUNT(*) n FROM render_jobs GROUP BY status",
            &[],
        )? {
            result.insert(
                row["status"].as_str().context("status")?.into(),
                row["n"].clone(),
            );
        }
        Ok(Value::Object(result))
    }
    pub fn pending_render_count(&self) -> Result<i64> {
        Ok(self.connect()?.query_row(
            "SELECT COUNT(*) FROM render_jobs WHERE status='pending'",
            [],
            |r| r.get(0),
        )?)
    }
    pub fn bind_render_assets(&self, id: i64, owner: &str, payload: &Value) -> Result<()> {
        if self.connect()?.execute(
            "UPDATE render_jobs SET payload=? WHERE id=? AND owner_token=? AND status='running'",
            params![crate::json_dumps(payload, false)?, id, owner],
        )? != 1
        {
            return Err(DataError::runtime("Render job lease was lost").into());
        }
        Ok(())
    }
    pub fn release_render(&self, id: i64, owner: &str) -> Result<()> {
        self.connect()?.execute("UPDATE render_jobs SET status='pending',owner_token='',lease_expires=0,updated_at=? WHERE id=? AND owner_token=? AND status='running'", params![now_utc(), id, owner])?;
        Ok(())
    }
    pub fn render_jobs(&self, limit: i64, offset: i64, status: &str) -> Result<Vec<Value>> {
        if status.is_empty() {
            rows(
                &self.connect()?,
                "SELECT * FROM render_jobs ORDER BY id DESC LIMIT ? OFFSET ?",
                &[&limit, &offset],
            )
        } else {
            rows(
                &self.connect()?,
                "SELECT * FROM render_jobs WHERE status=? ORDER BY id DESC LIMIT ? OFFSET ?",
                &[&status, &limit, &offset],
            )
        }
    }

    pub fn begin_submission(&self, request_key: &str, payload: &Value) -> Result<(Value, bool)> {
        let mut conn = self.connect()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row = tx
            .query_row(
                "SELECT * FROM publishing_submissions WHERE request_key=?",
                [request_key],
                json_row,
            )
            .optional()?;
        if let Some(existing) = row.as_ref()
            && existing["status"] != "rejected"
            && existing["status"] != "not_sent"
        {
            let result = existing.clone();
            tx.commit()?;
            return Ok((result, false));
        }
        let identifier = row
            .as_ref()
            .and_then(|r| r["id"].as_str())
            .map(str::to_owned)
            .unwrap_or_else(token);
        tx.execute("INSERT INTO publishing_submissions(id,request_key,status,request_json,created_at,updated_at) VALUES(?,?,'sending',?,?,?) ON CONFLICT(request_key) DO UPDATE SET status='sending',error='',updated_at=excluded.updated_at", params![identifier, request_key, crate::json_dumps(payload, false)?, now_utc(), now_utc()])?;
        tx.execute(
            "UPDATE publishing_submissions SET owner_token=?,lease_expires=? WHERE id=?",
            params![token(), epoch()? + 180.0, identifier],
        )?;
        let result = tx.query_row(
            "SELECT * FROM publishing_submissions WHERE id=?",
            [&identifier],
            json_row,
        )?;
        tx.commit()?;
        Ok((result, true))
    }
    pub fn update_submission(
        &self,
        id: &str,
        status: &str,
        receipt: &Value,
        error: &str,
        owner: Option<&str>,
    ) -> Result<()> {
        let mut conn = self.connect()?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row = tx
            .query_row(
                "SELECT * FROM publishing_submissions WHERE id=?",
                [id],
                json_row,
            )
            .optional()?;
        let Some(row) = row else {
            return Err(
                DataError::runtime("Lượt gửi đã đổi quyền sở hữu. Cần đối soát receipt.").into(),
            );
        };
        if owner.is_some_and(|o| row["owner_token"].as_str() != Some(o)) {
            return Err(
                DataError::runtime("Lượt gửi đã đổi quyền sở hữu. Cần đối soát receipt.").into(),
            );
        }
        let lease = row["lease_expires"].as_f64().context("lease")?;
        if owner.is_none() && row["status"] == "sending" && lease > epoch()? {
            return Err(DataError::runtime(
                "Lượt gửi đang hoạt động. Chờ kết quả trước khi đối soát.",
            )
            .into());
        }
        tx.execute("UPDATE publishing_submissions SET status=?,receipt_json=?,error=?,updated_at=?,lease_expires=?,owner_token=? WHERE id=?", params![status, crate::json_dumps(receipt, false)?, error, now_utc(), if status == "sending" { lease } else { 0.0 }, if owner.is_some() { row["owner_token"].as_str().context("owner")? } else { "" }, id])?;
        tx.commit()?;
        Ok(())
    }
    pub fn heartbeat_submission(&self, id: &str, owner: &str) -> Result<bool> {
        let now = epoch()?;
        Ok(self.connect()?.execute("UPDATE publishing_submissions SET lease_expires=?,updated_at=? WHERE id=? AND owner_token=? AND status='sending' AND lease_expires>?", params![now + 180.0, now_utc(), id, owner, now])? == 1)
    }
    pub fn submissions(
        &self,
        limit: i64,
        offset: i64,
        status: &str,
        identifier: &str,
    ) -> Result<Vec<Value>> {
        let mut clauses = Vec::new();
        let mut params: Vec<rusqlite::types::Value> = Vec::new();
        if status == "unresolved" {
            clauses.push("status IN ('unknown','sending')");
        } else if !status.is_empty() {
            clauses.push("status=?");
            params.push(status.to_owned().into());
        }
        if !identifier.is_empty() {
            clauses.push("id LIKE ? ESCAPE '\\'");
            params.push(
                format!(
                    "{}%",
                    identifier
                        .replace('\\', "\\\\")
                        .replace('%', "\\%")
                        .replace('_', "\\_")
                )
                .into(),
            );
        }
        let condition = if clauses.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", clauses.join(" AND "))
        };
        params.push(limit.into());
        params.push(offset.into());
        let conn = self.connect()?;
        Ok(conn.prepare(&format!("SELECT * FROM publishing_submissions{condition} ORDER BY updated_at DESC,id DESC LIMIT ? OFFSET ?"))?.query_map(params_from_iter(params), json_row)?.collect::<rusqlite::Result<Vec<_>>>()?)
    }
}
