//! Captured original Store scenarios; normalization excludes only UUID/clock noise.
use anyhow::{Context, Result};
use douyin_storage::{LicenseGrant, Store};
use serde_json::{Value, json};

fn normalize(value: &mut Value) {
    match value {
        Value::Array(values) => values.iter_mut().for_each(normalize),
        Value::Object(values) => {
            for (key, value) in values {
                if matches!(key.as_str(), "created_at" | "updated_at") {
                    *value = json!("TIME");
                } else if key == "owner_token" && value.as_str().is_some_and(|s| !s.is_empty()) {
                    *value = json!("OWNER");
                } else if key == "lease_expires" && value.as_f64().is_some_and(|s| s != 0.0) {
                    *value = json!("LIVE");
                } else {
                    normalize(value);
                }
            }
        }
        _ => {}
    }
}

fn scenario(seed: i64) -> Result<Value> {
    let directory = tempfile::tempdir()?;
    let store = Store::open(directory.path().join("state.db"))?;
    let mut result = json!({});
    let grant = LicenseGrant {
        original_url: format!("local://视频-{seed}"),
        creator: "private".into(),
        evidence: "proof".into(),
        commercial: true,
        derivative: true,
        platforms: "youtube".into(),
        expires_on: String::new(),
        evidence_file: String::new(),
        evidence_sha256: String::new(),
    };
    let source = store.save_source(&grant, Some("Nhà bếp"), Some(88.0), false)?;
    store.register_download_source(&grant, "Gia dụng")?;
    store.save_source(&grant, None, None, false)?;
    store.update_download(&grant.original_url, std::path::Path::new("ROOT/video.mp4"))?;
    result["sources"] = json!(store.sources(true, Some(51), 0)?);
    let product = store.save_product(
        "  Giá treo ",
        " Kitchen ",
        "https://shop.test/item?ref=1",
        " C ",
    )?;
    store.record_results(product, 100 + seed, 5, 25000.0)?;
    result["products"] = json!(store.products(100, 0)?);
    store.cache_set("key", "一")?;
    store.cache_set("key", "hai")?;
    result["cache"] = json!([store.cache_get("missing")?, store.cache_get("key")?]);
    store.record_publication(Some(source), "youtube", "2030", "provider", "accepted")?;
    result["publications"] = json!(store.publications()?);
    let one = (
        "one".into(),
        json!({"file":"ROOT/a.mp4","creator":"private","evidence":"proof","expires_on":"2030-01-01"}),
    );
    result["enqueue"] =
        json!(store.enqueue_renders(&[one.clone(), ("two".into(), json!({})), one])?);
    let first = store.claim_next_render()?.context("first claim")?;
    let id = first["id"].as_i64().context("claim id")?;
    let owner = first["owner_token"].as_str().context("owner")?;
    result["first_claim"] = first.clone();
    result["heartbeats"] = json!([
        store.heartbeat_render(id, owner)?,
        store.heartbeat_render(id, "wrong")?
    ]);
    if let Err(error) = store.finish_render(id, "", "", "wrong") {
        result["lost_render"] = json!(error.to_string());
    }
    store.bind_render_assets(id, owner, &json!({"bound":true}))?;
    store.finish_render(id, "", "bad", owner)?;
    result["retry"] = json!([store.retry_render(id)?, store.retry_render(id)?]);
    let next = store.claim_next_render()?.context("next claim")?;
    store
        .connect()?
        .execute("UPDATE render_jobs SET lease_expires=0 WHERE id=?", [id])?;
    result["expired_heartbeat"] =
        json!(store.heartbeat_render(id, next["owner_token"].as_str().context("owner")?)?);
    result["recovered"] = json!(store.recover_interrupted_renders()?);
    let current = store.claim_next_render()?.context("current claim")?;
    store.release_render(id, current["owner_token"].as_str().context("owner")?)?;
    store.scrub_private_metadata()?;
    let mut queue = store.render_jobs(100, 0, "")?;
    for row in &mut queue {
        row["payload"] = serde_json::from_str(row["payload"].as_str().context("payload")?)?;
    }
    result["queue"] = json!(queue);
    result["counts"] = store.render_counts()?;
    result["pending"] = json!(store.pending_render_count()?);
    let (submission, created) = store.begin_submission("request", &json!({"caption":"Nguồn"}))?;
    let id = submission["id"].as_str().context("submission id")?;
    let owner = submission["owner_token"].as_str().context("owner")?;
    result["submission_created"] = json!(created);
    result["submission_again"] = json!(store.begin_submission("request", &json!({}))?.1);
    if let Err(error) = store.update_submission(id, "not_sent", &json!({}), "", None) {
        result["live_submission"] = json!(error.to_string());
    }
    result["submission_heartbeat"] = json!(store.heartbeat_submission(id, owner)?);
    store.update_submission(
        id,
        "unknown",
        &json!({"media":{"id":"m"}}),
        "timeout",
        Some(owner),
    )?;
    result["reopened_again"] = json!(
        Store::open(&store.path)?
            .begin_submission("request", &json!({}))?
            .1
    );
    store.update_submission(id, "not_sent", &json!({}), "", None)?;
    let (resent, created) = store.begin_submission("request", &json!({}))?;
    result["resent"] = json!(created);
    store.update_submission(
        id,
        "accepted",
        &json!({"provider_ids":["p"]}),
        "",
        resent["owner_token"].as_str(),
    )?;
    let mut receipts = store.submissions(100, 0, "accepted", &id[..8])?;
    for row in &mut receipts {
        row["id"] = json!("SUBMISSION");
        row["request_json"] =
            serde_json::from_str(row["request_json"].as_str().context("request")?)?;
        row["receipt_json"] =
            serde_json::from_str(row["receipt_json"].as_str().context("receipt")?)?;
    }
    result["receipts"] = json!(receipts);
    result["literal_search"] = json!(store.submissions(100, 0, "", "%")?);
    normalize(&mut result);
    Ok(result)
}

#[test]
fn store_matches_ten_recorded_original_scenarios() -> Result<()> {
    let expected: Value = serde_json::from_str(include_str!("fixtures/store-scenarios.json"))?;
    for seed in 0..10 {
        assert_eq!(
            scenario(seed)?,
            expected[seed.to_string()],
            "original Store parity seed {seed}"
        );
    }
    Ok(())
}
