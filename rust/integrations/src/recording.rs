//! Temporary JSON boundary for differential verification against original APIs.
use crate::channels::{form_values, setting_fields};
use crate::postiz::validate_postiz_url;
use serde_json::{Value, json};
use std::collections::HashSet;

fn failed(kind: &str, message: impl Into<String>, posts: Value) -> Value {
    json!({"ok":false,"type":kind,"message":message.into(),"posts":posts})
}
fn key(value: &Value, name: &str) -> std::result::Result<Value, Value> {
    value
        .get(name)
        .cloned()
        .ok_or_else(|| failed("KeyError", format!("'{name}'"), json!([])))
}
fn operation(value: &Value) -> std::result::Result<Value, Value> {
    let name = key(value, "op")?;
    match name.as_str() {
        Some("url") => {
            let raw = key(value, "value")?;
            let text = raw.as_str().ok_or_else(|| {
                failed(
                    "AttributeError",
                    format!("'{}' object has no attribute 'rstrip'", python_type(&raw)),
                    json!([]),
                )
            })?;
            validate_postiz_url(text)
                .map(|s| json!(s))
                .map_err(|e| failed("ValueError", e.message, json!([])))
        }
        Some("receipt") => {
            let body = key(value, "body")?;
            let expected = key(value, "expected")?;
            let rows = expected.as_array().ok_or_else(|| {
                failed(
                    "TypeError",
                    format!("'{}' object is not iterable", python_type(&expected)),
                    json!([]),
                )
            })?;
            super::postiz::parse_created_posts_expected(&body, rows)
                .map(|rows| json!(rows))
                .map_err(|e| {
                    failed(
                        if e.kind == crate::ErrorKind::Type {
                            "TypeError"
                        } else {
                            "ReceiptUncertain"
                        },
                        e.message,
                        json!(e.partial_posts),
                    )
                })
        }
        Some("submission") => submission_operation(value),
        Some("gemini") => gemini_operation(value),
        Some("form") => {
            let schema = key(value, "schema")?;
            let error = value.get("error").and_then(Value::as_str).unwrap_or("");
            let fields = setting_fields(&schema);
            let enabled: HashSet<String> = value
                .get("enabled")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            let inputs = value
                .get("values")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            form_values(&fields, &inputs, &enabled, error)
                .map_err(|e| failed("ValueError", e.message, json!([])))
        }
        _ => Err(failed(
            "ValueError",
            "Unknown contract operation",
            json!([]),
        )),
    }
}
fn python_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "NoneType",
        Value::Bool(_) => "bool",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
        Value::String(_) => "str",
        Value::Number(n) => {
            if n.is_f64() {
                "float"
            } else {
                "int"
            }
        }
    }
}
pub fn contract(value: Value) -> Value {
    if !value.is_object() {
        let message = match value {
            Value::Array(_) => "list indices must be integers or slices, not str".to_owned(),
            Value::String(_) => "string indices must be integers, not 'str'".to_owned(),
            _ => format!("'{}' object is not subscriptable", python_type(&value)),
        };
        return failed("TypeError", message, json!([]));
    }
    match operation(&value) {
        Ok(result) => json!({"ok":true,"value":result}),
        Err(error) => error,
    }
}

fn gemini_operation(value: &Value) -> std::result::Result<Value, Value> {
    use crate::gemini::{Caption, GeminiClient, TranslationCache, TranslationOptions};
    use crate::{Error, ErrorKind, HttpRequest, HttpResponse, HttpTransport, RequestBody, Result};
    use std::collections::{HashMap, VecDeque};
    use std::sync::{Arc, Mutex};
    struct Cache(Mutex<HashMap<String, String>>);
    impl TranslationCache for Cache {
        fn get(&self, key: &str) -> Result<Option<String>> {
            Ok(self
                .0
                .lock()
                .map_err(|_| Error::new(ErrorKind::Io, "cache lock"))?
                .get(key)
                .cloned())
        }
        fn set(&self, key: &str, value: &str) -> Result<()> {
            self.0
                .lock()
                .map_err(|_| Error::new(ErrorKind::Io, "cache lock"))?
                .insert(key.to_owned(), value.to_owned());
            Ok(())
        }
    }
    struct Transport {
        responses: Mutex<VecDeque<Value>>,
        calls: Arc<Mutex<Vec<Value>>>,
    }
    impl HttpTransport for Transport {
        fn send(&self, request: HttpRequest) -> Result<HttpResponse> {
            let RequestBody::Json(body) = request.body else {
                return Err(Error::validation("expected JSON request"));
            };
            let model = request
                .url
                .rsplit("/models/")
                .next()
                .unwrap_or("")
                .trim_end_matches(":generateContent");
            self.calls
                .lock()
                .map_err(|_| Error::new(ErrorKind::Io, "calls lock"))?
                .push(json!({"model":model,"contents":body["contents"][0]["parts"][0]["text"]}));
            let response = self
                .responses
                .lock()
                .map_err(|_| Error::new(ErrorKind::Io, "responses lock"))?
                .pop_front()
                .ok_or_else(|| Error::validation("No response fixture"))?;
            if let Some(status) = response.get("error").and_then(Value::as_u64) {
                return Ok(HttpResponse {
                    status: status as u16,
                    body: vec![],
                });
            }
            Ok(HttpResponse {
                status: 200,
                body: serde_json::to_vec(
                    &json!({"candidates":[{"content":{"parts":[{"text":response}]}}]}),
                )?,
            })
        }
    }
    let responses = key(value, "responses")?
        .as_array()
        .cloned()
        .ok_or_else(|| failed("TypeError", "responses must be iterable", json!([])))?;
    let cache = Cache(Mutex::new(
        value
            .get("cache")
            .and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_owned())))
                    .collect()
            })
            .unwrap_or_default(),
    ));
    let calls = Arc::new(Mutex::new(Vec::new()));
    let entries: Vec<Caption> = serde_json::from_value(key(value, "entries")?)
        .map_err(|e| failed("ValueError", e.to_string(), json!([])))?;
    let entries = entries
        .into_iter()
        .map(|row| Caption {
            start_end: douyin_domain::text::strip(&row.start_end).to_owned(),
            text: douyin_domain::text::strip(&row.text).to_owned(),
        })
        .collect::<Vec<_>>();
    let transport = Arc::new(Transport {
        responses: Mutex::new(responses.into()),
        calls: calls.clone(),
    });
    let client = GeminiClient::with_transport("synthetic", transport)
        .map_err(|e| failed("RuntimeError", e.message, json!([])))?;
    let options = TranslationOptions {
        model: value
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or("explicit-model")
            .to_owned(),
        confirmed_free_tier: value
            .get("confirmed")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        glossary: value.get("glossary").cloned().unwrap_or(json!({})),
        context: value
            .get("context")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        review: value
            .get("review")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    };
    let result = client
        .translate(&entries, &cache, &options, &crate::CancelToken::new())
        .map_err(|e| {
            failed(
                match e.kind {
                    ErrorKind::Permission => "PermissionError",
                    ErrorKind::Validation => "ValueError",
                    ErrorKind::Json => "JSONDecodeError",
                    _ => "RuntimeError",
                },
                e.message,
                json!([]),
            )
        })?;
    Ok(
        json!({"captions":result,"calls":calls.lock().map_err(|_|failed("RuntimeError","calls lock",json!([])))?.clone(),"cache":cache.0.lock().map_err(|_|failed("RuntimeError","cache lock",json!([])))?.clone()}),
    )
}

fn submission_operation(value: &Value) -> std::result::Result<Value, Value> {
    use crate::submissions::{PublishRequest, SubmissionStore, submit_request};
    use crate::{
        CancelToken, Error, ErrorKind, HttpRequest, HttpResponse, HttpTransport, PostizClient,
        Result,
    };
    use std::sync::{Arc, Mutex};
    struct State {
        row: Value,
        writes: Vec<Value>,
    }
    struct Store {
        state: Mutex<State>,
        fail_accepted: bool,
        lose_owner: bool,
    }
    impl SubmissionStore for Store {
        fn begin_submission(&self, _: &str, _: &Value) -> Result<(Value, bool)> {
            let mut state = self.state.lock().unwrap();
            let created = state.row.is_null();
            if created {
                state.row = json!({"id":"submission","owner_token":"owner","status":"sending","receipt_json":"{}"});
            }
            Ok((state.row.clone(), created))
        }
        fn heartbeat_submission(&self, _: &str, token: &str) -> Result<bool> {
            Ok(token == "owner")
        }
        fn update_submission(
            &self,
            id: &str,
            status: &str,
            receipt: &Value,
            error: &str,
            token: &str,
        ) -> Result<()> {
            let mut state = self.state.lock().unwrap();
            state.writes.push(json!({"id":id,"status":status,"receipt":receipt,"error":error,"owner_token":token}));
            if status == "accepted" && self.fail_accepted {
                return Err(Error::new(ErrorKind::Io, "database is locked"));
            }
            if status == "unknown" && self.lose_owner {
                return Err(Error::new(
                    ErrorKind::Reconciliation,
                    "Lượt gửi đã hết quyền sở hữu.",
                ));
            }
            assert_eq!(token, "owner");
            state.row["status"] = json!(status);
            state.row["receipt_json"] = json!(receipt.to_string());
            Ok(())
        }
    }
    struct Transport {
        calls: Arc<Mutex<Vec<Value>>>,
        body: Value,
    }
    impl HttpTransport for Transport {
        fn send(&self, request: HttpRequest) -> Result<HttpResponse> {
            let upload = request.url.ends_with("/upload");
            self.calls
                .lock()
                .unwrap()
                .push(json!(if upload { "upload" } else { "posts" }));
            Ok(HttpResponse {
                status: 200,
                body: serde_json::to_vec(&if upload {
                    json!({"id":"media","path":"uploaded"})
                } else {
                    self.body.clone()
                })?,
            })
        }
    }
    fn outcome(result: Result<Value>) -> Value {
        match result {
            Ok(receipt) => json!({"ok":true,"receipt":receipt}),
            Err(error) => json!({"ok":false,"type":match error.kind {
                ErrorKind::Io => "OSError",
                ErrorKind::Reconciliation => "ReconciliationRequired",
                ErrorKind::ReceiptUncertain => "ReceiptUncertain",
                _ => "ValueError",
            },"message":error.message}),
        }
    }
    let run = || -> Result<Value> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("fixture.mp4");
        std::fs::write(&path, b"fixture")?;
        let calls = Arc::new(Mutex::new(Vec::new()));
        let client = PostizClient::with_transport(
            "synthetic",
            "https://fixture.test",
            Arc::new(Transport {
                calls: calls.clone(),
                body: value["body"].clone(),
            }),
        )?;
        let store = Arc::new(Store {
            state: Mutex::new(State {
                row: Value::Null,
                writes: Vec::new(),
            }),
            fail_accepted: value["fail_accepted"].as_bool().unwrap_or(false),
            lose_owner: value["lose_owner"].as_bool().unwrap_or(false),
        });
        let request = PublishRequest {
            asset: json!({"path":path,"sha256":"fixture"}),
            scheduled_at: "2099-01-01T00:00:00.000Z".to_owned(),
            integrations: value["expected"]
                .as_array()
                .unwrap()
                .iter()
                .map(|id| json!({"id":id,"provider":"youtube","settings":{"__type":"youtube"}}))
                .collect(),
            caption: "caption".to_owned(),
            base_url: "https://fixture.test".to_owned(),
        };
        let first = outcome(submit_request(
            store.clone(),
            &client,
            &request,
            &CancelToken::new(),
            &mut || Ok(()),
        ));
        let retry = outcome(submit_request(
            store.clone(),
            &client,
            &request,
            &CancelToken::new(),
            &mut || Ok(()),
        ));
        let state = store.state.lock().unwrap();
        let result = json!({"first":first,"retry":retry,"writes":state.writes,"status":state.row["status"],"calls":*calls.lock().unwrap()});
        Ok(result)
    };
    run().map_err(|error| failed("RuntimeError", error.message, json!([])))
}
