use crate::transport::{ReqwestTransport, check_cancelled};
use crate::{CancelToken, Error, ErrorKind, HttpRequest, HttpTransport, RequestBody, Result};
use chrono::{DateTime, SecondsFormat, Utc};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderPost {
    pub post_id: String,
    pub integration_id: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScheduleResult {
    pub response: Value,
    pub scheduled_at: String,
    pub target_count: usize,
    pub provider_ids: Vec<String>,
    pub provider_posts: Vec<ProviderPost>,
    pub media: Value,
}

pub fn parse_created_posts(body: &Value, expected: &HashSet<String>) -> Result<Vec<ProviderPost>> {
    let expected = expected.iter().cloned().collect();
    douyin_domain::postiz::parse_created_posts(body, &expected)
        .map(|rows| {
            rows.into_iter()
                .map(|r| ProviderPost {
                    post_id: r.post_id,
                    integration_id: r.integration_id,
                })
                .collect()
        })
        .map_err(|error| {
            let mut result = Error::new(ErrorKind::ReceiptUncertain, error.message);
            result.partial_posts = error
                .posts
                .into_iter()
                .map(|r| ProviderPost {
                    post_id: r.post_id,
                    integration_id: r.integration_id,
                })
                .collect();
            result
        })
}

/// The JSON boundary must retain every requested ID. Non-string IDs are
/// hashable in Python but cannot match the documented string receipt field.
/// Never silently filter them and accept a partial response as complete.
pub fn parse_created_posts_expected(body: &Value, expected: &[Value]) -> Result<Vec<ProviderPost>> {
    for id in expected {
        if id.is_array() || id.is_object() {
            return Err(Error::new(
                ErrorKind::Type,
                format!(
                    "unhashable type: '{}'",
                    if id.is_array() { "list" } else { "dict" }
                ),
            ));
        }
    }
    let strings: HashSet<String> = expected
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    let posts = parse_created_posts(body, &strings)?;
    if expected.iter().any(|id| !id.is_string()) {
        let mut error = Error::new(
            ErrorKind::ReceiptUncertain,
            "Postiz đã nhận lượt gửi nhưng receipt thiếu/trùng kênh hoặc sai cấu trúc. Cần đối soát trước khi gửi lại.",
        );
        error.partial_posts = posts;
        return Err(error);
    }
    Ok(posts)
}

pub fn validate_postiz_url(base_url: &str) -> Result<String> {
    let value = base_url.trim_end_matches('/');
    let parsed = match url::Url::parse(value) {
        Ok(parsed) => parsed,
        Err(url::ParseError::InvalidPort) => {
            // urllib.parse.urlsplit does not evaluate .port in the original
            // validator. Preserve that quirk here; PostizClient construction
            // separately checks the complete transport URL before any request.
            let offset = value.find("://").map(|n| n + 3).ok_or_else(invalid_url)?;
            let tail = &value[offset..];
            let end = offset + tail.find(['/', '?', '#']).unwrap_or(tail.len());
            let colon = value[..end]
                .rfind(':')
                .filter(|n| *n >= offset)
                .ok_or_else(invalid_url)?;
            let replaced = format!("{}:0{}", &value[..colon], &value[end..]);
            url::Url::parse(&replaced).map_err(|_| invalid_url())?
        }
        Err(_) => return Err(invalid_url()),
    };
    if parsed.scheme() != "https"
        || parsed.host_str().is_none()
        || !parsed.username().is_empty()
        || parsed.password().is_some_and(|p| !p.is_empty())
        || parsed.query().is_some_and(|q| !q.is_empty())
        || parsed.fragment().is_some_and(|f| !f.is_empty())
    {
        return Err(Error::validation(
            "Postiz API URL phải dùng HTTPS và không chứa tài khoản, query hoặc fragment.",
        ));
    }
    Ok(value.to_owned())
}

fn invalid_url() -> Error {
    Error::validation(
        "Postiz API URL phải dùng HTTPS và không chứa tài khoản, query hoặc fragment.",
    )
}

pub fn schedule_timestamp(value: DateTime<Utc>) -> Result<String> {
    if value <= Utc::now() {
        return Err(Error::validation("Lịch đăng phải trong tương lai."));
    }
    Ok(value.to_rfc3339_opts(SecondsFormat::Millis, true))
}

#[derive(Clone)]
pub struct PostizClient {
    pub base_url: String,
    api_key: String,
    account: String,
    transport: Arc<dyn HttpTransport>,
}
struct CacheRow {
    key: (String, String, String),
    loaded: Instant,
    value: Value,
}
static SCHEMAS: OnceLock<Mutex<VecDeque<CacheRow>>> = OnceLock::new();
fn cache() -> &'static Mutex<VecDeque<CacheRow>> {
    SCHEMAS.get_or_init(|| Mutex::new(VecDeque::new()))
}
pub fn clear_schema_cache() {
    if let Ok(mut entries) = cache().lock() {
        entries.clear();
    }
}

impl PostizClient {
    pub fn new(api_key: &str, base_url: &str) -> Result<Self> {
        Self::with_transport(api_key, base_url, Arc::new(ReqwestTransport::new()?))
    }
    pub fn with_transport(
        api_key: &str,
        base_url: &str,
        transport: Arc<dyn HttpTransport>,
    ) -> Result<Self> {
        if api_key
            .trim_matches(douyin_domain::text::is_python_whitespace)
            .is_empty()
        {
            return Err(Error::validation("Cần API key của Postiz."));
        }
        let base_url = validate_postiz_url(base_url)?;
        url::Url::parse(&base_url).map_err(|e| Error::validation(e.to_string()))?;
        Ok(Self {
            base_url,
            api_key: api_key
                .trim_matches(douyin_domain::text::is_python_whitespace)
                .to_owned(),
            account: hex::encode(Sha256::digest(
                api_key
                    .trim_matches(douyin_domain::text::is_python_whitespace)
                    .as_bytes(),
            )),
            transport,
        })
    }
    fn request(
        &self,
        method: &'static str,
        path: &str,
        body: RequestBody,
        query: Vec<(String, String)>,
        timeout: u64,
    ) -> Result<Value> {
        self.transport
            .send(HttpRequest {
                method,
                url: format!("{}{}", self.base_url, path),
                headers: vec![("Authorization".to_owned(), self.api_key.clone())],
                query,
                body,
                timeout: Duration::from_secs(timeout),
            })?
            .ensure_success()?
            .json()
    }
    pub fn integrations(&self) -> Result<Vec<Value>> {
        let payload = self.request(
            "GET",
            "/public/v1/integrations",
            RequestBody::Empty,
            vec![],
            120,
        )?;
        if let Some(rows) = payload.as_array() {
            return Ok(rows.clone());
        }
        for name in ["integrations", "data"] {
            if let Some(rows) = payload.get(name).and_then(Value::as_array) {
                return Ok(rows.clone());
            }
        }
        Err(Error::validation(
            "Postiz trả định dạng danh sách tích hợp không xác định.",
        ))
    }
    pub fn integration_settings(
        &self,
        identifier: &str,
        refresh: bool,
        cancel: &CancelToken,
    ) -> Result<Value> {
        check_cancelled(cancel)?;
        let key = (
            self.base_url.clone(),
            self.account.clone(),
            identifier.to_owned(),
        );
        {
            let mut rows = cache()
                .lock()
                .map_err(|_| Error::new(ErrorKind::Io, "Schema cache lock poisoned"))?;
            if !refresh
                && let Some(index) = rows
                    .iter()
                    .position(|r| r.key == key && r.loaded.elapsed() < Duration::from_secs(300))
                && let Some(row) = rows.remove(index)
            {
                let value = row.value.clone();
                rows.push_back(row);
                return Ok(value);
            }
        }
        // urllib.parse.quote(..., safe="") still preserves RFC unreserved punctuation.
        let encoded = utf8_percent_encode(identifier, NON_ALPHANUMERIC)
            .to_string()
            .replace("%2D", "-")
            .replace("%2E", ".")
            .replace("%5F", "_")
            .replace("%7E", "~");
        let value = self.request(
            "GET",
            &format!("/public/v1/integration-settings/{encoded}"),
            RequestBody::Empty,
            vec![],
            120,
        )?;
        check_cancelled(cancel)?;
        let schema = value
            .get("output")
            .and_then(|v| v.get("settings"))
            .filter(|v| v.is_object())
            .ok_or_else(|| Error::validation("Postiz chưa trả schema settings hợp lệ cho kênh."))?
            .clone();
        let mut rows = cache()
            .lock()
            .map_err(|_| Error::new(ErrorKind::Io, "Schema cache lock poisoned"))?;
        rows.retain(|row| row.key != key);
        rows.push_back(CacheRow {
            key,
            loaded: Instant::now(),
            value: schema.clone(),
        });
        while rows.len() > 128 {
            rows.pop_front();
        }
        Ok(schema)
    }
    pub fn posts(&self, start: DateTime<Utc>, end: DateTime<Utc>) -> Result<Vec<Value>> {
        let value = self.request(
            "GET",
            "/public/v1/posts",
            RequestBody::Empty,
            vec![
                ("startDate".to_owned(), python_isoformat(start)),
                ("endDate".to_owned(), python_isoformat(end)),
            ],
            120,
        )?;
        let rows = if value.is_object() {
            value.get("posts")
        } else {
            Some(&value)
        };
        rows.and_then(Value::as_array)
            .cloned()
            .ok_or_else(|| Error::validation("Postiz trả danh sách bài không hợp lệ."))
    }
    pub fn upload(&self, video: &Path) -> Result<Value> {
        let extension = video
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        if !video.is_file() || !["mp4", "mov"].contains(&extension.as_str()) {
            return Err(Error::validation(
                "Chỉ được tải lên file video MP4/MOV có thật.",
            ));
        }
        let filename = video
            .file_name()
            .ok_or_else(|| Error::validation("Không có tên video."))?
            .to_string_lossy()
            .into_owned();
        let value = self.request(
            "POST",
            "/public/v1/upload",
            RequestBody::Upload {
                path: video.to_path_buf(),
                filename,
            },
            vec![],
            120,
        )?;
        if !value.is_object()
            || !value.get("id").is_some_and(json_truthy)
            || !value.get("path").is_some_and(json_truthy)
        {
            return Err(Error::validation(
                "Postiz không trả về id/path của video đã upload.",
            ));
        }
        Ok(json!({"id":value["id"],"path":value["path"]}))
    }
    #[expect(
        clippy::too_many_arguments,
        reason = "Scheduling retains distinct uploaded and asset-verification hooks around the single remote write"
    )]
    pub fn schedule(
        &self,
        video: &Path,
        scheduled: DateTime<Utc>,
        integrations: &[Value],
        caption: &str,
        cancel: &CancelToken,
        on_uploaded: &mut dyn FnMut(&Value) -> Result<()>,
        verify_asset: &mut dyn FnMut() -> Result<()>,
    ) -> Result<ScheduleResult> {
        if integrations.is_empty() {
            return Err(Error::validation("Phải chọn ít nhất một kênh đích."));
        }
        if caption
            .trim_matches(douyin_domain::text::is_python_whitespace)
            .is_empty()
        {
            return Err(Error::validation(
                "Cần mô tả bài đăng (bao gồm nguồn tác giả).",
            ));
        }
        let when = schedule_timestamp(scheduled)?;
        if !video.is_file() {
            return Err(Error::new(ErrorKind::Io, format!("{}", video.display())));
        }
        let mut seen: Vec<Value> = Vec::new();
        let mut posts = Vec::new();
        for entry in integrations {
            let id = entry.get("id").filter(|v| json_truthy(v));
            let provider = entry.get("provider").and_then(Value::as_str).filter(|s| {
                !s.trim_matches(douyin_domain::text::is_python_whitespace)
                    .is_empty()
            });
            let (Some(id), Some(provider)) = (id, provider) else {
                return Err(Error::validation("Thiếu integration id hoặc provider."));
            };
            let settings = entry
                .get("settings")
                .filter(|v| v.is_object())
                .ok_or_else(|| {
                    Error::validation("Cần cấu hình provider từ Postiz; không tự đoán quyền/API.")
                })?;
            if id.is_array() || id.is_object() {
                return Err(Error::new(
                    ErrorKind::Type,
                    format!(
                        "unhashable type: '{}'",
                        if id.is_array() { "list" } else { "dict" }
                    ),
                ));
            }
            if seen
                .iter()
                .any(|existing| douyin_storage::identity::python_value_equal(existing, id))
            {
                continue;
            }
            seen.push(id.clone());
            if settings.get("__type").and_then(Value::as_str) != Some(provider) {
                return Err(Error::validation("settings.__type phải trùng provider."));
            }
            posts.push(json!({"integration":{"id":id},"value":[{"content":caption.trim_matches(douyin_domain::text::is_python_whitespace),"image":[]}],"settings":settings}));
        }
        check_cancelled(cancel)?;
        let media = self.upload(video)?;
        on_uploaded(&media)?;
        verify_asset()?;
        check_cancelled(cancel)?;
        for post in &mut posts {
            post["value"][0]["image"] = json!([media.clone()]);
        }
        let expected: Vec<Value> = posts
            .iter()
            .map(|p| p["integration"]["id"].clone())
            .collect();
        let payload =
            json!({"type":"schedule","date":when,"shortLink":false,"tags":[],"posts":posts});
        let response = self
            .transport
            .send(HttpRequest {
                method: "POST",
                url: format!("{}/public/v1/posts", self.base_url),
                headers: vec![("Authorization".to_owned(), self.api_key.clone())],
                query: vec![],
                body: RequestBody::Json(payload),
                timeout: Duration::from_secs(90),
            })?
            .ensure_success()?;
        let body = response.json().map_err(|_| {
            Error::new(
                ErrorKind::ReceiptUncertain,
                "Postiz đã nhận lượt gửi nhưng receipt không phải JSON. Cần đối soát.",
            )
        })?;
        let receipt = parse_created_posts_expected(&body, &expected)?;
        Ok(ScheduleResult {
            response: body,
            scheduled_at: when,
            target_count: posts.len(),
            provider_ids: receipt.iter().map(|r| r.post_id.clone()).collect(),
            provider_posts: receipt,
            media,
        })
    }
    pub fn load_channel_schemas(
        &self,
        refresh: bool,
        concurrency: usize,
        cancel: &CancelToken,
    ) -> Result<Vec<Value>> {
        if !(1..=4).contains(&concurrency) {
            return Err(Error::validation(
                "Chỉ tải đồng thời từ 1 đến 4 cấu hình kênh.",
            ));
        }
        check_cancelled(cancel)?;
        let channels = self.integrations()?;
        check_cancelled(cancel)?;
        let mut output = channels.clone();
        // Workers claim the next index only after cancellation has been checked.
        let next = std::sync::atomic::AtomicUsize::new(0);
        let results = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..concurrency.min(channels.len()) {
                scope.spawn(|| {
                    loop {
                        if cancel.is_cancelled() {
                            break;
                        }
                        let index = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        let Some(channel) = channels.get(index) else {
                            break;
                        };
                        let id = channel.get("id").map(value_string).unwrap_or_default();
                        let result = self.integration_settings(&id, refresh, cancel);
                        let mut row = channel.clone();
                        match result {
                            Ok(schema) => row["schema"] = schema,
                            Err(error) if error.kind == ErrorKind::Cancelled => break,
                            Err(error) => {
                                row["schema_error"] = Value::String(format!(
                                    "Chưa lấy được cấu hình kênh · {}",
                                    python_error_class(&error)
                                ))
                            }
                        }
                        if let Ok(mut rows) = results.lock() {
                            rows.push((index, row));
                        }
                    }
                });
            }
        });
        check_cancelled(cancel)?;
        let rows = results
            .into_inner()
            .map_err(|_| Error::new(ErrorKind::Io, "Schema result lock poisoned"))?;
        for (index, row) in rows {
            output[index] = row;
        }
        Ok(output)
    }
}

pub(crate) fn value_string(value: &Value) -> String {
    match value {
        Value::Bool(true) => "True".to_owned(),
        Value::Bool(false) => "False".to_owned(),
        Value::Null => "None".to_owned(),
        Value::String(s) => s.clone(),
        _ => value.to_string(),
    }
}
pub(crate) fn json_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(v) => *v,
        Value::Number(v) => v.as_f64() != Some(0.0),
        Value::String(v) => !v.is_empty(),
        Value::Array(v) => !v.is_empty(),
        Value::Object(v) => !v.is_empty(),
    }
}
fn python_error_class(error: &Error) -> &'static str {
    match error.kind {
        ErrorKind::Http => "HTTPStatusError",
        ErrorKind::Network => "ConnectError",
        ErrorKind::Json => "JSONDecodeError",
        ErrorKind::Type => "TypeError",
        _ => "ValueError",
    }
}

fn python_isoformat(value: DateTime<Utc>) -> String {
    value.to_rfc3339_opts(
        if value.timestamp_subsec_micros() == 0 {
            SecondsFormat::Secs
        } else {
            SecondsFormat::Micros
        },
        false,
    )
}
