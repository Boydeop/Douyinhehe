//! Durable publishing orchestration. A timeout is never permission to resend.
use crate::postiz::{json_truthy, schedule_timestamp, validate_postiz_url, value_string};
use crate::{CancelToken, Error, ErrorKind, PostizClient, Result};
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

pub trait SubmissionStore: Send + Sync {
    fn begin_submission(&self, key: &str, request: &Value) -> Result<(Value, bool)>;
    fn heartbeat_submission(&self, id: &str, token: &str) -> Result<bool>;
    fn update_submission(
        &self,
        id: &str,
        status: &str,
        receipt: &Value,
        error: &str,
        token: &str,
    ) -> Result<()>;
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PublishRequest {
    pub asset: Value,
    pub scheduled_at: String,
    pub integrations: Vec<Value>,
    pub caption: String,
    pub base_url: String,
}
impl PublishRequest {
    /// The caller supplies an inspected immutable AssetRef DTO and verifies it
    /// again at send time. No path-only identity is accepted by the submitter.
    pub fn capture(
        asset: Value,
        scheduled: DateTime<Utc>,
        integrations: &[Value],
        caption: &str,
        base_url: &str,
    ) -> Result<Self> {
        if !asset.get("sha256").is_some_and(json_truthy)
            || !asset.get("path").is_some_and(json_truthy)
        {
            return Err(Error::validation("Asset thiếu đường dẫn hoặc SHA-256."));
        }
        let mut unique = BTreeMap::new();
        for entry in integrations {
            let id = entry
                .get("id")
                .ok_or_else(|| Error::validation("Thiếu integration id hoặc provider."))?;
            unique
                .entry(value_string(id))
                .or_insert_with(|| entry.clone());
        }
        Ok(Self {
            asset,
            scheduled_at: schedule_timestamp(scheduled)?,
            integrations: unique.into_values().collect(),
            caption: caption
                .trim_matches(douyin_domain::text::is_python_whitespace)
                .to_owned(),
            base_url: validate_postiz_url(base_url)?,
        })
    }
    pub fn to_json(&self) -> Result<Value> {
        Ok(serde_json::to_value(self)?)
    }
    pub fn key(&self) -> Result<String> {
        let mut value = self.to_json()?;
        value["asset"] = json!({"sha256":self.asset["sha256"]});
        douyin_storage::canonical_sha256(&value)
            .map_err(|e| Error::new(ErrorKind::Json, e.to_string()))
    }
}
struct Lease {
    stop: Arc<(Mutex<bool>, Condvar)>,
    worker: Option<std::thread::JoinHandle<()>>,
}
impl Lease {
    fn start(store: Arc<dyn SubmissionStore>, id: String, token: String) -> Self {
        let stop = Arc::new((Mutex::new(false), Condvar::new()));
        let signal = stop.clone();
        let worker = std::thread::spawn(move || {
            loop {
                let (lock, condition) = &*signal;
                let Ok(stopped) = lock.lock() else {
                    return;
                };
                if *stopped {
                    return;
                }
                let Ok((stopped, _)) = condition.wait_timeout(stopped, Duration::from_secs(10))
                else {
                    return;
                };
                if *stopped {
                    return;
                }
                drop(stopped);
                if matches!(store.heartbeat_submission(&id, &token), Ok(false)) {
                    return;
                }
            }
        });
        Self {
            stop,
            worker: Some(worker),
        }
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        let (lock, condition) = &*self.stop;
        if let Ok(mut stopped) = lock.lock() {
            *stopped = true;
            condition.notify_all();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub fn submit_request(
    store: Arc<dyn SubmissionStore>,
    client: &PostizClient,
    request: &PublishRequest,
    cancel: &CancelToken,
    verify_asset: &mut dyn FnMut() -> Result<()>,
) -> Result<Value> {
    let (submission, created) = store.begin_submission(&request.key()?, &request.to_json()?)?;
    if !created {
        if submission.get("status").and_then(Value::as_str) == Some("accepted") {
            let receipt = submission
                .get("receipt_json")
                .and_then(Value::as_str)
                .ok_or_else(|| Error::new(ErrorKind::Json, "Receipt JSON bị thiếu."))?;
            return Ok(serde_json::from_str(receipt)?);
        }
        return Err(Error::new(
            ErrorKind::Reconciliation,
            "Lượt gửi trước chưa xác định kết quả. Đối soát trong Postiz trước khi gửi lại.",
        ));
    }
    let id = submission
        .get("id")
        .map(value_string)
        .ok_or_else(|| Error::validation("Submission không có id."))?;
    let token = submission
        .get("owner_token")
        .and_then(Value::as_str)
        .ok_or_else(|| Error::validation("Submission không có owner token."))?
        .to_owned();
    let mut receipt = json!({"submission_id":submission["id"],"scheduled_at":request.scheduled_at,"target_count":request.integrations.len(),"provider_ids":[],"provider_posts":[],"media":null});
    let mut remote_accepted = false;
    let result = (|| {
        verify_asset()?;
        if !store.heartbeat_submission(&id, &token)? {
            return Err(Error::new(
                ErrorKind::Reconciliation,
                "Lượt gửi đã hết quyền sở hữu. Cần đối soát trước khi gửi tiếp.",
            ));
        }
        let _lease = Lease::start(store.clone(), id.clone(), token.clone());
        let path = request
            .asset
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::validation("Asset path không hợp lệ."))?;
        let scheduled = DateTime::parse_from_rfc3339(&request.scheduled_at)
            .map_err(|e| Error::validation(e.to_string()))?
            .with_timezone(&Utc);
        let mut uploaded = |media: &Value| {
            receipt["media"] = media.clone();
            store.update_submission(&id, "sending", &receipt, "", &token)
        };
        let mut verify = || {
            verify_asset()?;
            if !store.heartbeat_submission(&id, &token)? {
                return Err(Error::new(
                    ErrorKind::Reconciliation,
                    "Lượt gửi đã hết quyền sở hữu. Cần đối soát trước khi gửi tiếp.",
                ));
            }
            Ok(())
        };
        let result = client.schedule(
            Path::new(path),
            scheduled,
            &request.integrations,
            &request.caption,
            cancel,
            &mut uploaded,
            &mut verify,
        )?;
        drop(_lease);
        remote_accepted = true;
        receipt["provider_ids"] = json!(result.provider_ids);
        receipt["provider_posts"] = json!(result.provider_posts);
        receipt["status"] = json!("accepted");
        // Persistence belongs inside the guarded operation too: a transient
        // accepted-write failure must retain the remote evidence as unknown.
        store.update_submission(&id, "accepted", &receipt, "", &token)?;
        Ok(())
    })();
    match result {
        Ok(()) => Ok(receipt),
        Err(error) => {
            if error.kind == ErrorKind::ReceiptUncertain {
                receipt["provider_ids"] = json!(
                    error
                        .partial_posts
                        .iter()
                        .map(|r| r.post_id.clone())
                        .collect::<Vec<_>>()
                );
                receipt["provider_posts"] = json!(error.partial_posts);
            }
            let status = if remote_accepted {
                "unknown"
            } else if error.kind == ErrorKind::Cancelled {
                "not_sent"
            } else if error.definitive() {
                "rejected"
            } else {
                "unknown"
            };
            receipt["status"] = json!(status);
            // Production adapters additionally apply runtime redaction to this string.
            let message = douyin_runtime::logging::redact(&error.to_string(), &[])
                .chars()
                .take(1000)
                .collect::<String>();
            store.update_submission(&id, status, &receipt, &message, &token)?;
            Err(error)
        }
    }
}

pub fn reconciliation_candidates(client: &PostizClient, submission: &Value) -> Result<Vec<Value>> {
    let request: Value = serde_json::from_str(
        submission
            .get("request_json")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::validation("Request JSON bị thiếu."))?,
    )?;
    let scheduled = DateTime::parse_from_rfc3339(
        request
            .get("scheduled_at")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::validation("Lịch bị thiếu."))?,
    )
    .map_err(|e| Error::validation(e.to_string()))?
    .with_timezone(&Utc);
    let targets: Vec<Value> = request
        .get("integrations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| v.get("id").cloned())
        .collect();
    let caption = request
        .get("caption")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim_matches(douyin_domain::text::is_python_whitespace);
    let mut results = Vec::new();
    for post in client.posts(
        scheduled - ChronoDuration::days(1),
        scheduled + ChronoDuration::days(1),
    )? {
        let date = post
            .get("publishDate")
            .and_then(Value::as_str)
            .unwrap_or("");
        let same_time =
            DateTime::parse_from_rfc3339(date).is_ok_and(|v| v.with_timezone(&Utc) == scheduled);
        let integration = post.get("integration").and_then(|v| v.get("id"));
        if post.get("id").is_some_and(json_truthy)
            && integration.is_some_and(|id| targets.contains(id))
            && same_time
            && post
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim_matches(douyin_domain::text::is_python_whitespace)
                == caption
        {
            results.push(json!({"id":value_string(&post["id"]),"integration_id":post["integration"]["id"],"state":post.get("state").map(value_string).unwrap_or_default(),"scheduled_at":date}));
        }
    }
    Ok(results)
}

impl SubmissionStore for douyin_storage::Store {
    fn begin_submission(&self, key: &str, request: &Value) -> Result<(Value, bool)> {
        douyin_storage::Store::begin_submission(self, key, request).map_err(crate::storage_error)
    }
    fn heartbeat_submission(&self, id: &str, token: &str) -> Result<bool> {
        douyin_storage::Store::heartbeat_submission(self, id, token).map_err(crate::storage_error)
    }
    fn update_submission(
        &self,
        id: &str,
        status: &str,
        receipt: &Value,
        error: &str,
        token: &str,
    ) -> Result<()> {
        douyin_storage::Store::update_submission(self, id, status, receipt, error, Some(token))
            .map_err(crate::storage_error)
    }
}

pub fn submit_captured(
    store: Arc<douyin_storage::Store>,
    client: &PostizClient,
    request: &PublishRequest,
    cancel: &CancelToken,
) -> Result<Value> {
    let asset: douyin_storage::assets::AssetRef = serde_json::from_value(request.asset.clone())?;
    let mut verify = || {
        asset
            .verify_with(&|| cancel.check().map_err(anyhow::Error::from))
            .map_err(crate::classify_asset_error)
    };
    submit_request(store, client, request, cancel, &mut verify)
}

impl PublishRequest {
    pub fn capture_file(
        video: &Path,
        scheduled: DateTime<Utc>,
        integrations: &[Value],
        caption: &str,
        base_url: &str,
        expected_identity: Option<&douyin_storage::files::FileIdentity>,
        cancel: &CancelToken,
    ) -> Result<Self> {
        if let Some(expected) = expected_identity
            && &douyin_storage::files::file_identity(video).map_err(crate::storage_error)?
                != expected
        {
            return Err(Error::validation(
                "Video thay đổi sau khi xem lại. Hãy xem lại bản mới trước khi gửi.",
            ));
        }
        let asset = douyin_storage::assets::AssetRef::inspect_with(video, 1, &|| {
            cancel.check().map_err(anyhow::Error::from)
        })
        .map_err(|e| {
            if cancel.is_cancelled() {
                Error::cancelled()
            } else {
                crate::storage_error(e)
            }
        })?;
        if let Some(expected) = expected_identity
            && &douyin_storage::files::file_identity(video).map_err(crate::storage_error)?
                != expected
        {
            return Err(Error::validation("Video thay đổi trong khi chuẩn bị gửi."));
        }
        Self::capture(
            serde_json::to_value(asset)?,
            scheduled,
            integrations,
            caption,
            base_url,
        )
    }
}
