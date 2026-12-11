use chrono::{Duration, Utc};
use douyin_integrations::channels::{
    ChannelSelection, form_values, selected_channels, setting_fields,
};
use douyin_integrations::gemini::{Caption, GeminiClient, TranslationCache, TranslationOptions};
use douyin_integrations::postiz::{clear_schema_cache, validate_postiz_url};
use douyin_integrations::submissions::{PublishRequest, SubmissionStore, submit_request};
use douyin_integrations::*;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

struct Transport<F: Fn(HttpRequest) -> Result<HttpResponse> + Send + Sync>(F);
impl<F: Fn(HttpRequest) -> Result<HttpResponse> + Send + Sync> HttpTransport for Transport<F> {
    fn send(&self, request: HttpRequest) -> Result<HttpResponse> {
        (self.0)(request)
    }
}
fn response(value: Value) -> HttpResponse {
    HttpResponse {
        status: 200,
        body: serde_json::to_vec(&value).expect("fixture is serializable"),
    }
}
fn channel(id: &str) -> Value {
    json!({"id":id,"provider":"youtube","settings":{"__type":"youtube"}})
}

#[test]
fn upload_schedule_contract_and_callback_order() {
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("Nguồn video.mov");
    std::fs::write(&video, b"video fixture").unwrap();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let saved = calls.clone();
    let transport = Arc::new(Transport(move |request: HttpRequest| {
        assert_eq!(
            request.headers[0],
            ("Authorization".to_owned(), "synthetic-secret".to_owned())
        );
        saved.lock().unwrap().push(request.clone());
        if request.url.ends_with("/upload") {
            match request.body {
                RequestBody::Upload { path, filename } => {
                    assert_eq!(filename, "Nguồn video.mov");
                    assert!(path.is_file());
                }
                _ => panic!("expected streaming upload"),
            }
            return Ok(response(
                json!({"id":"media","path":"https://files.test/x.mp4","unused":"omit"}),
            ));
        }
        let RequestBody::Json(payload) = request.body else {
            panic!("expected JSON posts")
        };
        assert_eq!(payload["type"], "schedule");
        assert_eq!(payload["shortLink"], false);
        assert_eq!(payload["tags"], json!([]));
        assert_eq!(payload["posts"].as_array().unwrap().len(), 2);
        assert_eq!(payload["posts"][0]["value"][0]["content"], "Nguồn: tác giả");
        assert_eq!(
            payload["posts"][0]["value"][0]["image"],
            json!([{"id":"media","path":"https://files.test/x.mp4"}])
        );
        assert_eq!(request.timeout, std::time::Duration::from_secs(90));
        Ok(response(
            json!([{"postId":"post-b","integration":"b"},{"postId":"post-a","integration":"a"}]),
        ))
    }));
    let client =
        PostizClient::with_transport(" synthetic-secret ", "https://postiz.test/", transport)
            .unwrap();
    let order = Mutex::new(Vec::new());
    let result = client
        .schedule(
            &video,
            Utc::now() + Duration::days(1),
            &[channel("a"), channel("a"), channel("b")],
            " Nguồn: tác giả ",
            &CancelToken::new(),
            &mut |_| {
                order.lock().unwrap().push("upload");
                Ok(())
            },
            &mut || {
                order.lock().unwrap().push("verify");
                Ok(())
            },
        )
        .unwrap();
    assert_eq!(*order.lock().unwrap(), vec!["upload", "verify"]);
    assert_eq!(result.provider_ids, vec!["post-b", "post-a"]);
    assert_eq!(result.target_count, 2);
    assert_eq!(calls.lock().unwrap().len(), 2);
}

#[test]
fn cancelled_after_upload_is_not_posted() {
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("x.mp4");
    std::fs::write(&video, b"x").unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let saved = calls.clone();
    let cancel = CancelToken::new();
    let client = PostizClient::with_transport(
        "synthetic",
        "https://cancel.test",
        Arc::new(Transport(move |_| {
            saved.fetch_add(1, Ordering::SeqCst);
            Ok(response(json!({"id":"m","path":"p"})))
        })),
    )
    .unwrap();
    let error = client
        .schedule(
            &video,
            Utc::now() + Duration::days(1),
            &[channel("a")],
            "caption",
            &cancel,
            &mut |_| {
                cancel.cancel();
                Ok(())
            },
            &mut || Ok(()),
        )
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Cancelled);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn schema_cache_is_account_server_and_channel_specific_and_detached() {
    clear_schema_cache();
    let calls = Arc::new(AtomicUsize::new(0));
    let saved = calls.clone();
    let transport = Arc::new(Transport(move |_: HttpRequest| {
        saved.fetch_add(1, Ordering::SeqCst);
        Ok(response(
            json!({"output":{"settings":{"properties":{"title":{"type":"string"}}}}}),
        ))
    }));
    let load = |key: &str, base: &str, id: &str, refresh: bool| {
        PostizClient::with_transport(key, base, transport.clone())
            .unwrap()
            .integration_settings(id, refresh, &CancelToken::new())
            .unwrap()
    };
    let mut first = load("one", "https://cache.test", "a", false);
    first["properties"] = json!({});
    assert!(
        !load("one", "https://cache.test", "a", false)["properties"]
            .as_object()
            .unwrap()
            .is_empty()
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    load("two", "https://cache.test", "a", false);
    load("one", "https://other-cache.test", "a", false);
    load("one", "https://cache.test", "b", false);
    load("one", "https://cache.test", "a", true);
    assert_eq!(calls.load(Ordering::SeqCst), 5);
}

#[test]
fn schema_requests_are_bounded_ordered_and_encoded() {
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let a = active.clone();
    let p = peak.clone();
    let transport = Arc::new(Transport(move |request: HttpRequest| {
        if request.url.ends_with("/integrations") {
            return Ok(response(json!(
                (0..11)
                    .map(|i| json!({"id":format!("/{i}?#中文"),"identifier":"youtube"}))
                    .collect::<Vec<_>>()
            )));
        }
        assert!(!request.url.contains('中'));
        assert!(request.url.contains("%2F"));
        assert!(request.url.contains("%3F%23"));
        let count = a.fetch_add(1, Ordering::SeqCst) + 1;
        p.fetch_max(count, Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(15));
        a.fetch_sub(1, Ordering::SeqCst);
        Ok(response(json!({"output":{"settings":{"properties":{}}}})))
    }));
    let client =
        PostizClient::with_transport("synthetic-parallel", "https://parallel.test", transport)
            .unwrap();
    let output = client
        .load_channel_schemas(true, 4, &CancelToken::new())
        .unwrap();
    assert_eq!(output.len(), 11);
    assert_eq!(output[10]["id"], "/10?#中文");
    assert!(output.iter().all(|v| v.get("schema").is_some()));
    assert_eq!(peak.load(Ordering::SeqCst), 4);
}

#[test]
fn nullable_integer_and_optional_fields_keep_correct_types() {
    let schema = json!({"properties":{"__type":{"type":"string"},"count":{"type":["null","integer"]},"title":{"type":"string"},"duet":{"type":"boolean"}},"required":["count"]});
    let fields = setting_fields(&schema);
    let mut values = serde_json::Map::new();
    values.insert("count".to_owned(), json!(3.0));
    let result = form_values(&fields, &values, &HashSet::new(), "").unwrap();
    assert_eq!(result, json!({"count":3}));
    assert!(result["count"].is_i64());
    let selected = selected_channels(
        &[json!({"id":"a","identifier":"youtube","schema":schema})],
        &[ChannelSelection {
            selected: true,
            values,
            enabled: HashSet::new(),
        }],
    )
    .unwrap();
    assert_eq!(
        selected[0]["settings"],
        json!({"__type":"youtube","count":3})
    );
}

#[derive(Default)]
struct Cache(Mutex<HashMap<String, String>>);
impl TranslationCache for Cache {
    fn get(&self, key: &str) -> Result<Option<String>> {
        Ok(self.0.lock().unwrap().get(key).cloned())
    }
    fn set(&self, key: &str, value: &str) -> Result<()> {
        self.0
            .lock()
            .unwrap()
            .insert(key.to_owned(), value.to_owned());
        Ok(())
    }
}
fn options() -> TranslationOptions {
    TranslationOptions {
        model: "gemini-explicit".to_owned(),
        confirmed_free_tier: true,
        glossary: json!({"收纳":"lưu trữ"}),
        context: "Gia dụng".to_owned(),
        review: true,
    }
}
#[test]
fn gemini_batches_reviews_caches_and_preserves_timestamps() {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let saved = calls.clone();
    let client=GeminiClient::with_transport("synthetic-gemini",Arc::new(Transport(move|request:HttpRequest|{
  assert!(request.url.ends_with("/models/gemini-explicit:generateContent"));
  assert_eq!(request.headers[0],("x-goog-api-key".to_owned(),"synthetic-gemini".to_owned()));
  let RequestBody::Json(body)=&request.body else{panic!("expected Gemini JSON")};
  let prompt=body["contents"][0]["parts"][0]["text"].as_str().unwrap();
  assert!(prompt.contains("\"context\": \"Gia dụng\""));assert!(prompt.contains("\"glossary\": {\"收纳\": \"lưu trữ\"}"));
  let json_data:Value=serde_json::from_str(prompt.split_once('\n').unwrap().1).unwrap();
  let len=json_data["chinese"].as_array().unwrap().len();
  let review=json_data.get("draft_vi").is_some();saved.lock().unwrap().push(request);
  let translated=(0..len).map(|_|if review{" Đã hậu kiểm "}else{" Bản dịch "}).collect::<Vec<_>>();
  Ok(response(json!({"candidates":[{"content":{"parts":[{"text":format!("```json\n{}\n```",serde_json::to_string(&translated).unwrap())}]}}]})))
 }))).unwrap();
    let entries = (0..17)
        .map(|i| Caption {
            start_end: format!("stamp-{i}"),
            text: format!("收纳{i}"),
        })
        .collect::<Vec<_>>();
    let cache = Cache::default();
    let result = client
        .translate(&entries, &cache, &options(), &CancelToken::new())
        .unwrap();
    assert_eq!(result.len(), 17);
    assert_eq!(result[16].start_end, "stamp-16");
    assert_eq!(result[0].text, "Đã hậu kiểm");
    assert_eq!(calls.lock().unwrap().len(), 4);
    let cached = client
        .translate(&entries, &cache, &options(), &CancelToken::new())
        .unwrap();
    assert_eq!(cached[0].text, "Đã hậu kiểm");
    assert_eq!(calls.lock().unwrap().len(), 4);
}

#[test]
fn gemini_free_tier_is_required_and_quota_never_falls_back() {
    let count = Arc::new(AtomicUsize::new(0));
    let saved = count.clone();
    let client = GeminiClient::with_transport(
        "synthetic",
        Arc::new(Transport(move |_| {
            saved.fetch_add(1, Ordering::SeqCst);
            Ok(HttpResponse {
                status: 429,
                body: vec![],
            })
        })),
    )
    .unwrap();
    let entries = vec![Caption {
        start_end: "time".to_owned(),
        text: "中文".to_owned(),
    }];
    let mut opts = options();
    opts.confirmed_free_tier = false;
    assert_eq!(
        client
            .translate(&entries, &Cache::default(), &opts, &CancelToken::new())
            .unwrap_err()
            .kind,
        ErrorKind::Permission
    );
    assert_eq!(count.load(Ordering::SeqCst), 0);
    opts.confirmed_free_tier = true;
    let error = client
        .translate(&entries, &Cache::default(), &opts, &CancelToken::new())
        .unwrap_err();
    assert!(error.message.contains("không tự đổi model"));
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

#[derive(Default)]
struct Store(Mutex<Value>);
impl SubmissionStore for Store {
    fn begin_submission(&self, _key: &str, request: &Value) -> Result<(Value, bool)> {
        let mut state = self.0.lock().unwrap();
        if state.is_null() {
            *state = json!({"id":"submission","status":"sending","owner_token":"owner","receipt_json":"{}","request_json":request.to_string()});
            Ok((state.clone(), true))
        } else {
            Ok((state.clone(), false))
        }
    }
    fn heartbeat_submission(&self, _id: &str, _token: &str) -> Result<bool> {
        Ok(true)
    }
    fn update_submission(
        &self,
        _id: &str,
        status: &str,
        receipt: &Value,
        _error: &str,
        _token: &str,
    ) -> Result<()> {
        let mut row = self.0.lock().unwrap();
        row["status"] = json!(status);
        row["receipt_json"] = json!(receipt.to_string());
        Ok(())
    }
}
#[test]
fn uncertain_receipt_keeps_media_partial_ids_and_prevents_resend() {
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("x.mp4");
    std::fs::write(&video, b"video").unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let saved = calls.clone();
    let client = PostizClient::with_transport(
        "synthetic",
        "https://uncertain.test",
        Arc::new(Transport(move |request: HttpRequest| {
            saved.fetch_add(1, Ordering::SeqCst);
            Ok(response(if request.url.ends_with("/upload") {
                json!({"id":"media","path":"path"})
            } else {
                json!([{"postId":"one","integration":"a"}])
            }))
        })),
    )
    .unwrap();
    let store = Arc::new(Store::default());
    let request = PublishRequest::capture(
        json!({"path":video,"sha256":"fixture-sha"}),
        Utc::now() + Duration::days(1),
        &[channel("a"), channel("b")],
        "caption",
        "https://uncertain.test",
    )
    .unwrap();
    let error = submit_request(
        store.clone(),
        &client,
        &request,
        &CancelToken::new(),
        &mut || Ok(()),
    )
    .unwrap_err();
    assert_eq!(error.kind, ErrorKind::ReceiptUncertain);
    let state = store.0.lock().unwrap().clone();
    assert_eq!(state["status"], "unknown");
    let receipt: Value = serde_json::from_str(state["receipt_json"].as_str().unwrap()).unwrap();
    assert_eq!(receipt["media"]["id"], "media");
    assert_eq!(receipt["provider_ids"], json!(["one"]));
    assert_eq!(
        submit_request(
            store,
            &client,
            &request,
            &CancelToken::new(),
            &mut || Ok(())
        )
        .unwrap_err()
        .kind,
        ErrorKind::Reconciliation
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn validated_urls_reject_secrets_non_https_and_fragments() {
    for value in [
        "http://api.postiz.com",
        "https://u:p@example.test",
        "https://example.test?q=1",
        "https://example.test/#token",
        "not-a-url",
    ] {
        assert!(validate_postiz_url(value).is_err());
    }
    assert_eq!(
        validate_postiz_url("https://example.test/base///").unwrap(),
        "https://example.test/base"
    );
}

#[test]
fn real_http_transport_streams_multipart_and_does_not_follow_redirects() {
    use douyin_integrations::transport::ReqwestTransport;
    let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
    let address = server.server_addr().to_string();
    let host = format!("http://{address}");
    let thread = std::thread::spawn(move || {
        for index in 0..2 {
            let mut request = server.recv().unwrap();
            assert_eq!(
                request
                    .headers()
                    .iter()
                    .find(|h| h.field.equiv("Authorization"))
                    .unwrap()
                    .value
                    .as_str(),
                "synthetic-http"
            );
            if index == 0 {
                assert_eq!(request.url(), "/public/v1/upload");
                assert!(request.headers().iter().any(|h| {
                    h.field.equiv("Content-Type")
                        && h.value
                            .as_str()
                            .starts_with("multipart/form-data; boundary=")
                }));
                let mut data = Vec::new();
                request.as_reader().read_to_end(&mut data).unwrap();
                let text = String::from_utf8_lossy(&data);
                assert!(text.contains("name=\"file\""));
                assert!(text.contains("filename=\"sample.mp4\""));
                assert!(text.contains("Content-Type: video/mp4"));
                assert!(text.contains("real-video-bytes"));
                request
                    .respond(
                        tiny_http::Response::from_string(
                            "{\"id\":\"media\",\"path\":\"uploaded\"}",
                        )
                        .with_header(
                            "Content-Type: application/json"
                                .parse::<tiny_http::Header>()
                                .unwrap(),
                        ),
                    )
                    .unwrap();
            } else {
                assert_eq!(request.url(), "/public/v1/integrations");
                request
                    .respond(
                        tiny_http::Response::empty(302).with_header(
                            "Location: http://127.0.0.1:1/not-followed"
                                .parse::<tiny_http::Header>()
                                .unwrap(),
                        ),
                    )
                    .unwrap();
            }
        }
    });
    struct LocalTransport {
        host: String,
        real: ReqwestTransport,
    }
    impl HttpTransport for LocalTransport {
        fn send(&self, mut request: HttpRequest) -> Result<HttpResponse> {
            let parsed = url::Url::parse(&request.url).unwrap();
            request.url = format!("{}{}", self.host, parsed.path());
            self.real.send(request)
        }
    }
    let client = PostizClient::with_transport(
        "synthetic-http",
        "https://api.postiz.test",
        Arc::new(LocalTransport {
            host,
            real: ReqwestTransport::new().unwrap(),
        }),
    )
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("sample.mp4");
    std::fs::write(&video, b"real-video-bytes").unwrap();
    assert_eq!(
        client.upload(&video).unwrap(),
        json!({"id":"media","path":"uploaded"})
    );
    let error = client.integrations().unwrap_err();
    assert_eq!(error.kind, ErrorKind::Http);
    assert_eq!(error.status, Some(302));
    thread.join().unwrap();
}

#[test]
fn persistent_submission_reopens_without_duplicate_remote_write() {
    use douyin_integrations::submissions::submit_captured;
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("existing.mp4");
    std::fs::write(&video, b"stable video").unwrap();
    let database = dir.path().join("state.db");
    let store = Arc::new(douyin_storage::Store::open(&database).unwrap());
    let scheduled = Utc::now() + Duration::days(1);
    let request = PublishRequest::capture_file(
        &video,
        scheduled,
        &[channel("b"), channel("a"), channel("b")],
        " Nguồn ",
        "https://persist.test",
        None,
        &CancelToken::new(),
    )
    .unwrap();
    assert_eq!(request.integrations.len(), 2);
    assert_eq!(request.integrations[0]["id"], "a");
    let calls = Arc::new(AtomicUsize::new(0));
    let saved = calls.clone();
    let client = PostizClient::with_transport(
        "synthetic",
        "https://persist.test",
        Arc::new(Transport(move |request: HttpRequest| {
            saved.fetch_add(1, Ordering::SeqCst);
            Ok(response(if request.url.ends_with("/upload") {
                json!({"id":"media","path":"path"})
            } else {
                json!([{"postId":"pa","integration":"a"},{"postId":"pb","integration":"b"}])
            }))
        })),
    )
    .unwrap();
    let receipt = submit_captured(store, &client, &request, &CancelToken::new()).unwrap();
    assert_eq!(receipt["status"], "accepted");
    let reopened = Arc::new(douyin_storage::Store::open(&database).unwrap());
    assert_eq!(
        submit_captured(reopened, &client, &request, &CancelToken::new()).unwrap(),
        receipt
    );
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn changed_asset_is_rejected_before_any_network_call() {
    use douyin_integrations::submissions::submit_captured;
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("x.mp4");
    std::fs::write(&video, b"original").unwrap();
    let request = PublishRequest::capture_file(
        &video,
        Utc::now() + Duration::days(1),
        &[channel("a")],
        "Nguồn",
        "https://change.test",
        None,
        &CancelToken::new(),
    )
    .unwrap();
    std::fs::write(&video, b"changed!").unwrap();
    let client = PostizClient::with_transport(
        "synthetic",
        "https://change.test",
        Arc::new(Transport(|_: HttpRequest| {
            panic!("changed asset must not upload")
        })),
    )
    .unwrap();
    let store = Arc::new(douyin_storage::Store::open(dir.path().join("state.db")).unwrap());
    let error = submit_captured(store.clone(), &client, &request, &CancelToken::new()).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Validation);
    let (row, created) = store
        .begin_submission(&request.key().unwrap(), &request.to_json().unwrap())
        .unwrap();
    // Rejected submissions can be explicitly re-approved, unlike unknown remote outcomes.
    assert!(created);
    assert_eq!(row["status"], "sending");
}

#[test]
fn srt_translation_publishes_atomically_and_preserves_target_on_quota() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("Trung.srt");
    let target = dir.path().join("Việt.srt");
    std::fs::write(&source, "\u{feff}1\n00:00:00,000 --> 00:00:01,000\n中文\n").unwrap();
    std::fs::write(&target, "previous user file").unwrap();
    let denied = GeminiClient::with_transport(
        "synthetic",
        Arc::new(Transport(|_| {
            Ok(HttpResponse {
                status: 429,
                body: vec![],
            })
        })),
    )
    .unwrap();
    let mut opts = options();
    opts.review = false;
    assert!(
        denied
            .translate_file(
                &source,
                &target,
                &Cache::default(),
                &opts,
                &CancelToken::new()
            )
            .is_err()
    );
    assert_eq!(
        std::fs::read_to_string(&target).unwrap(),
        "previous user file"
    );
    let client = GeminiClient::with_transport(
        "synthetic",
        Arc::new(Transport(|_| {
            Ok(response(
                json!({"candidates":[{"content":{"parts":[{"text":"[\"Tiếng Việt\"]"}]}}]}),
            ))
        })),
    )
    .unwrap();
    assert_eq!(
        client
            .translate_file(
                &source,
                &target,
                &Cache::default(),
                &opts,
                &CancelToken::new()
            )
            .unwrap(),
        target
    );
    assert_eq!(
        std::fs::read_to_string(&target).unwrap(),
        "1\n00:00:00,000 --> 00:00:01,000\nTiếng Việt\n"
    );
    let cancel = CancelToken::new();
    cancel.cancel();
    std::fs::write(&target, "retained after cancel").unwrap();
    assert!(
        client
            .translate_file(&source, &target, &Cache::default(), &opts, &cancel)
            .is_err()
    );
    assert_eq!(
        std::fs::read_to_string(&target).unwrap(),
        "retained after cancel"
    );
}

#[test]
fn srt_file_translation_normalizes_cr_and_consumes_exactly_one_bom() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("Trung CR.srt");
    let target = dir.path().join("Việt CR.srt");
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let client = GeminiClient::with_transport(
        "synthetic",
        Arc::new(Transport(move |_| {
            observed.fetch_add(1, Ordering::SeqCst);
            Ok(response(
                json!({"candidates":[{"content":{"parts":[{"text":"[\"Tiếng Việt\"]"}]}}]}),
            ))
        })),
    )
    .unwrap();
    let mut opts = options();
    opts.review = false;
    let body = "\u{feff}1\r00:00:00,000 --> 00:00:01,000\r中文\r字幕\r";
    std::fs::write(&source, body).unwrap();
    client
        .translate_file(
            &source,
            &target,
            &Cache::default(),
            &opts,
            &CancelToken::new(),
        )
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(&target).unwrap(),
        "1\n00:00:00,000 --> 00:00:01,000\nTiếng Việt\n"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    std::fs::write(&source, "\u{feff}".to_owned() + body).unwrap();
    std::fs::write(&target, "preserved on invalid source").unwrap();
    let error = client
        .translate_file(
            &source,
            &target,
            &Cache::default(),
            &opts,
            &CancelToken::new(),
        )
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::Validation);
    assert_eq!(
        std::fs::read_to_string(&target).unwrap(),
        "preserved on invalid source"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn every_original_publishing_target_is_required_and_error_categories_survive() {
    use douyin_integrations::submissions::submit_captured;
    let golden: Value =
        serde_json::from_str(include_str!("fixtures/original-publishing.json")).unwrap();
    for case in golden["cases"].as_array().unwrap() {
        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("fixture.mp4");
        std::fs::write(&video, b"original-publishing-fixture").unwrap();
        let configurations = case["ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| json!({"id":id,"provider":"youtube","settings":{"__type":"youtube"}}))
            .collect::<Vec<_>>();
        let scheduled = chrono::DateTime::parse_from_rfc3339("2099-01-01T00:00:00+00:00")
            .unwrap()
            .with_timezone(&Utc);
        let request = PublishRequest::capture_file(
            &video,
            scheduled,
            &configurations,
            "Nguồn fixture",
            "https://fixture.postiz.test",
            None,
            &CancelToken::new(),
        )
        .unwrap();
        assert_eq!(
            request.key().unwrap(),
            case["request_key"],
            "{} identity",
            case["name"]
        );
        let calls = Arc::new(Mutex::new(Vec::new()));
        let payloads = Arc::new(Mutex::new(Vec::new()));
        let saved_calls = calls.clone();
        let saved_payloads = payloads.clone();
        let body = case["body"].clone();
        let client = PostizClient::with_transport(
            "synthetic",
            "https://fixture.postiz.test",
            Arc::new(Transport(move |request: HttpRequest| {
                let path = url::Url::parse(&request.url).unwrap().path().to_owned();
                saved_calls.lock().unwrap().push(path.clone());
                if path.ends_with("/upload") {
                    return Ok(response(json!({"id":"media","path":"uploaded"})));
                }
                let RequestBody::Json(payload) = request.body else {
                    panic!("posts must contain JSON")
                };
                saved_payloads.lock().unwrap().push(payload);
                Ok(response(body.clone()))
            })),
        )
        .unwrap();
        let store = Arc::new(douyin_storage::Store::open(dir.path().join("state.db")).unwrap());
        let cancel = CancelToken::new();
        if case["cancelled"] == true {
            cancel.cancel();
        }
        let result = submit_captured(store.clone(), &client, &request, &cancel);
        let expected = &case["outcome"];
        match result {
            Ok(receipt) => {
                assert_eq!(expected["ok"], true, "{} unexpected success", case["name"]);
                assert_eq!(receipt["provider_posts"], expected["provider_posts"]);
            }
            Err(error) => {
                assert_eq!(
                    expected["ok"], false,
                    "{} unexpected failure {error}",
                    case["name"]
                );
                let class = match error.kind {
                    ErrorKind::Type => "TypeError",
                    ErrorKind::Validation => "ValueError",
                    ErrorKind::ReceiptUncertain => "ReceiptUncertain",
                    ErrorKind::Cancelled => "CancelledError",
                    _ => "other",
                };
                assert_eq!(
                    class,
                    expected["kind"].as_str().unwrap(),
                    "{} error class",
                    case["name"]
                );
                assert_eq!(
                    error.message, expected["message"],
                    "{} message",
                    case["name"]
                );
                assert_eq!(
                    json!(error.partial_posts),
                    expected["posts"],
                    "{} partial evidence",
                    case["name"]
                );
            }
        }
        assert_eq!(
            json!(*calls.lock().unwrap()),
            case["calls"],
            "{} call paths",
            case["name"]
        );
        assert_eq!(
            json!(*payloads.lock().unwrap()),
            case["post_payloads"],
            "{} payloads",
            case["name"]
        );
        let row = store.submissions(1, 0, "", "").unwrap().remove(0);
        assert_eq!(
            row["status"], case["status"],
            "{} ledger status",
            case["name"]
        );
        let receipt: Value = serde_json::from_str(row["receipt_json"].as_str().unwrap()).unwrap();
        assert_eq!(receipt["media"], case["receipt_media"]);
        assert_eq!(receipt["provider_posts"], case["receipt_posts"]);
    }
}

#[test]
fn asset_cancellation_and_io_do_not_become_definitive_rejection() {
    let cancelled = douyin_integrations::classify_asset_error(anyhow::Error::new(
        douyin_runtime::RuntimeError::Cancelled { partial: None },
    ));
    assert_eq!(cancelled.kind, ErrorKind::Cancelled);
    assert!(!cancelled.definitive());
    let missing = douyin_integrations::classify_asset_error(anyhow::Error::new(
        std::io::Error::new(std::io::ErrorKind::NotFound, "missing"),
    ));
    assert_eq!(missing.kind, ErrorKind::Io);
    assert!(!missing.definitive());
    let changed = douyin_integrations::classify_asset_error(anyhow::Error::new(
        douyin_storage::DataError::value("changed"),
    ));
    assert_eq!(changed.kind, ErrorKind::Validation);
    assert!(changed.definitive());
}

#[test]
fn remote_receipts_survive_accepted_write_failure_and_never_bypass_owner_fence() {
    let fixtures: Value =
        serde_json::from_str(include_str!("fixtures/original-receipt-persistence.json")).unwrap();
    for case in fixtures["cases"].as_array().unwrap() {
        let actual = douyin_integrations::recording::contract(case["input"].clone());
        assert_eq!(actual, case["expected"], "input: {}", case["input"]);
        let result = &actual["value"];
        assert_eq!(result["calls"], json!(["upload", "posts"]));
        assert_eq!(result["retry"]["type"], "ReconciliationRequired");
        let writes = result["writes"].as_array().unwrap();
        let last = writes.last().unwrap();
        assert_eq!(last["status"], "unknown");
        assert_eq!(last["owner_token"], "owner");
        assert_eq!(last["receipt"]["provider_ids"][0], "remote-p");
        assert_eq!(last["receipt"]["provider_posts"][0]["integration_id"], "a");
        assert!(
            writes
                .iter()
                .all(|row| row["status"] != "rejected" && row["status"] != "not_sent")
        );
    }
}
