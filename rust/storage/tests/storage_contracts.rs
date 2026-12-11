use anyhow::Result;
use douyin_storage::{
    LicenseGrant, Store,
    assets::{AssetRef, create_asset},
    canonical_json,
    files::{atomic_write_text, file_sha256},
    projects::{ProjectVersions, load_project, save_project},
    settings::Preferences,
};
use serde_json::{Value, json};
use std::{
    fs,
    sync::{Arc, Barrier},
};

fn grant(url: &str) -> LicenseGrant {
    LicenseGrant {
        original_url: url.into(),
        creator: "private".into(),
        evidence: "private".into(),
        commercial: true,
        derivative: true,
        platforms: "youtube".into(),
        expires_on: String::new(),
        evidence_file: String::new(),
        evidence_sha256: String::new(),
    }
}

#[test]
fn legacy_schema_keeps_records_and_adds_only_missing_columns() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("legacy.db");
    let conn = rusqlite::Connection::open(&path)?;
    conn.execute_batch("CREATE TABLE sources(id INTEGER PRIMARY KEY,url TEXT UNIQUE NOT NULL,creator TEXT NOT NULL,evidence TEXT NOT NULL,commercial INTEGER NOT NULL,derivative INTEGER NOT NULL,platforms TEXT NOT NULL,niche TEXT NOT NULL,score REAL NOT NULL,file_path TEXT NOT NULL,created_at TEXT NOT NULL); INSERT INTO sources VALUES(1,'old','Creator','proof',1,1,'youtube','decor',88,'','old');")?;
    drop(conn);
    let store = Store::open(&path)?;
    let rows = store.sources(false, None, 0)?;
    assert_eq!(rows[0]["url"], "old");
    assert_eq!(rows[0]["niche"], "decor");
    assert!(rows[0].get("creator").is_none());
    let conn = store.connect()?;
    assert_eq!(
        conn.query_row("SELECT creator FROM sources", [], |r| r.get::<_, String>(0))?,
        "Creator"
    );
    assert_eq!(
        conn.query_row("SELECT evidence_sha256 FROM sources", [], |r| r
            .get::<_, String>(0))?,
        ""
    );
    assert_eq!(
        conn.query_row("PRAGMA foreign_keys", [], |r| r.get::<_, i64>(0))?,
        1
    );
    Ok(())
}

#[test]
fn sources_products_cache_and_publications_preserve_behavior() -> Result<()> {
    let root = tempfile::tempdir()?;
    let store = Store::open(root.path().join("data.db"))?;
    let id = store.save_source(&grant("local://视频"), Some("Nhà bếp"), Some(88.0), false)?;
    store.register_download_source(&grant("local://视频"), "Gia dụng")?;
    store.save_source(&grant("local://视频"), None, None, false)?;
    assert_eq!(store.sources(false, None, 0)?[0]["score"], 88.0);
    assert_eq!(store.sources(false, None, 0)?[0]["niche"], "Nhà bếp");
    assert!(store.sources(true, Some(51), 0)?.is_empty());
    store.update_download("local://视频", &root.path().join("视频.mp4"))?;
    assert_eq!(store.sources(true, Some(51), 0)?.len(), 1);
    let product = store.save_product(
        "  Giá treo ",
        " Kitchen ",
        "https://shop.test/item?ref=1",
        " C ",
    )?;
    store.record_results(product, 100, 5, 25000.0)?;
    assert_eq!(store.products(51, 0)?[0]["name"], "Giá treo");
    assert!(store.record_results(product, 1, 2, 1.0).is_err());
    assert!(store.record_results(product, 1, 1, f64::NAN).is_err());
    assert!(store.record_results(product + 99, 1, 1, 1.0).is_err());
    assert_eq!(store.cache_get("x")?, None);
    store.cache_set("x", "一")?;
    store.cache_set("x", "hai")?;
    assert_eq!(store.cache_get("x")?, Some("hai".into()));
    store.record_publication(Some(id), "youtube", "2030", "provider", "accepted")?;
    assert_eq!(store.publications()?[0]["provider_id"], "provider");
    assert!(
        store
            .record_publication(Some(id + 999), "youtube", "2030", "bad", "accepted")
            .is_err()
    );
    Ok(())
}

#[test]
fn rights_expiry_hash_and_private_scrub_remain_enforced() -> Result<()> {
    let root = tempfile::tempdir()?;
    let evidence = root.path().join("evidence.pdf");
    fs::write(&evidence, b"proof")?;
    let mut license = grant("local://a");
    license.evidence_file = evidence.display().to_string();
    license.evidence_sha256 = file_sha256(&evidence)?;
    license.validate()?;
    fs::write(&evidence, b"changed")?;
    assert!(license.validate().is_err());
    license.evidence_file.clear();
    license.evidence_sha256.clear();
    license.expires_on = "2000-01-01".into();
    assert!(license.validate().is_err());
    let store = Store::open(root.path().join("db"))?;
    store.enqueue_renders(&[("key".into(),json!({"creator":"private","evidence":"proof","evidence_file":"path","evidence_sha256":"hash","expires_on":"2030-01-01"}))])?;
    store.scrub_private_metadata()?;
    let row = store.render_jobs(1, 0, "")?.remove(0);
    let payload: Value = serde_json::from_str(
        row["payload"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("payload"))?,
    )?;
    assert_eq!(payload["creator"], "");
    assert_eq!(payload["expires_on"], "2030-01-01");
    assert!(payload.get("evidence_file").is_none());
    Ok(())
}

#[test]
fn render_ownership_recovery_and_retry_are_atomic() -> Result<()> {
    let root = tempfile::tempdir()?;
    let store = Store::open(root.path().join("queue.db"))?;
    assert_eq!(
        store.enqueue_renders(&[
            ("k1".into(), json!({})),
            ("k1".into(), json!({})),
            ("k2".into(), json!({}))
        ])?,
        (2, 1)
    );
    let first = store
        .claim_next_render()?
        .ok_or_else(|| anyhow::anyhow!("claim"))?;
    let id = first["id"].as_i64().ok_or_else(|| anyhow::anyhow!("id"))?;
    let owner = first["owner_token"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("owner"))?;
    assert_eq!(first["status"], "pending");
    assert_eq!(first["attempts"], 0);
    assert!(store.heartbeat_render(id, owner)?);
    assert!(!store.heartbeat_render(id, "wrong")?);
    assert!(store.finish_render(id, "", "", "wrong").is_err());
    assert!(store.bind_render_assets(id, "wrong", &json!({})).is_err());
    store.bind_render_assets(id, owner, &json!({"assets":1}))?;
    store.finish_render(id, "", "bad", owner)?;
    assert!(store.retry_render(id)?);
    assert!(!store.retry_render(id)?);
    let claim = store
        .claim_next_render()?
        .ok_or_else(|| anyhow::anyhow!("claim"))?;
    let token = claim["owner_token"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("owner"))?;
    assert_eq!(store.recover_interrupted_renders()?, 0);
    store
        .connect()?
        .execute("UPDATE render_jobs SET lease_expires=0 WHERE id=?", [id])?;
    assert!(!store.heartbeat_render(id, token)?);
    assert!(store.finish_render(id, "x", "", token).is_err());
    assert_eq!(store.recover_interrupted_renders()?, 1);
    let claim = store
        .claim_next_render()?
        .ok_or_else(|| anyhow::anyhow!("claim"))?;
    store.release_render(
        id,
        claim["owner_token"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("owner"))?,
    )?;
    assert_eq!(store.pending_render_count()?, 2);
    assert_eq!(store.render_counts()?["pending"], 2);
    assert_eq!(store.render_jobs(1, 1, "pending")?.len(), 1);
    Ok(())
}

#[test]
fn two_render_claimants_never_claim_the_same_row() -> Result<()> {
    let root = tempfile::tempdir()?;
    let store = Store::open(root.path().join("claim.db"))?;
    store.enqueue_renders(&[("k".into(), json!({}))])?;
    let barrier = Arc::new(Barrier::new(2));
    let mut workers = Vec::new();
    for _ in 0..2 {
        let s = store.clone();
        let b = barrier.clone();
        workers.push(std::thread::spawn(move || {
            b.wait();
            s.claim_next_render()
        }));
    }
    let mut claimed = 0;
    for worker in workers {
        if worker
            .join()
            .map_err(|_| anyhow::anyhow!("worker panic"))??
            .is_some()
        {
            claimed += 1;
        }
    }
    assert_eq!(claimed, 1);
    Ok(())
}

#[test]
fn durable_submission_dedup_uncertainty_and_owner_checks_survive_reopen() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("submissions.db");
    let store = Store::open(&path)?;
    let (first, created) = store.begin_submission("request", &json!({"caption":"Nguồn"}))?;
    assert!(created);
    let id = first["id"].as_str().ok_or_else(|| anyhow::anyhow!("id"))?;
    let owner = first["owner_token"]
        .as_str()
        .ok_or_else(|| anyhow::anyhow!("owner"))?;
    assert!(!store.begin_submission("request", &json!({}))?.1);
    assert!(
        store
            .update_submission(id, "not_sent", &json!({}), "", None)
            .is_err()
    );
    assert!(
        store
            .update_submission(id, "accepted", &json!({}), "", Some("wrong"))
            .is_err()
    );
    assert!(store.heartbeat_submission(id, owner)?);
    store.update_submission(
        id,
        "unknown",
        &json!({"media":{"id":"m"}}),
        "timeout",
        Some(owner),
    )?;
    let reopened = Store::open(path)?;
    let (same, created) = reopened.begin_submission("request", &json!({}))?;
    assert!(!created);
    assert_eq!(same["status"], "unknown");
    reopened.update_submission(id, "not_sent", &json!({}), "", None)?;
    assert!(reopened.begin_submission("request", &json!({}))?.1);
    let row = reopened.submissions(51, 0, "unresolved", "")?.remove(0);
    assert_eq!(row["id"], id);
    assert!(!reopened.heartbeat_submission(id, "wrong")?);
    reopened.update_submission(
        id,
        "accepted",
        &json!({"provider_ids":["p"]}),
        "",
        row["owner_token"].as_str(),
    )?;
    assert_eq!(reopened.submissions(1, 0, "accepted", &id[..8])?.len(), 1);
    assert!(reopened.submissions(51, 0, "", "%")?.is_empty());
    assert_eq!(
        reopened.begin_submission("request", &json!({}))?.0["status"],
        "accepted"
    );
    Ok(())
}

#[test]
fn project_snapshot_and_assets_keep_newer_edits_and_old_files() -> Result<()> {
    let root = tempfile::tempdir()?;
    let hint = root.path().join("voice.wav");
    fs::write(&hint, b"prior")?;
    let first = create_asset(&hint, 1, |target| {
        fs::write(target, b"first")?;
        Ok(target.to_owned())
    })?;
    let second = create_asset(&hint, 2, |target| {
        fs::write(target, b"second")?;
        Ok(target.to_owned())
    })?;
    assert_ne!(first.path, second.path);
    assert_eq!(fs::read(&hint)?, b"prior");
    first.verify()?;
    assert_eq!(AssetRef::from_json(&first.to_json()?)?, first);
    let mut versions = ProjectVersions::new(json!({"brightness":0.0}));
    let saving = versions.begin_save(json!({"brightness":0.2}));
    versions.capture(json!({"brightness":0.4}));
    versions.finish_save(&saving);
    assert!(versions.is_dirty(json!({"brightness":0.4})));
    assert_eq!(versions.saved.payload["brightness"], 0.2);
    let source = root.path().join("video.mp4");
    fs::write(&source, b"video")?;
    let state = json!({"output_size":[720,1280],"fit_mode":"pad","mask_mode":"blur","brightness":0.2,"contrast":1.0,"saturation":1.0,"trim_start":0.0,"trim_end":0.0,"masks":[],"cta":"Xin chào","source_url":"local://a","subtitle":"","voice":first.path,"voice_asset":first.to_json()?,"subtitle_asset":null});
    let path = root.path().join("project.dhproject.json");
    save_project(
        &path,
        &json!({"clips":[{"path":source,"state":state}],"output_folder":"out"}),
    )?;
    assert_eq!(load_project(&path)?.clips.len(), 1);
    fs::write(&first.path, b"changed")?;
    assert!(load_project(&path).is_err());
    Ok(())
}

#[test]
fn atomic_unicode_text_and_qsettings_import_do_not_drop_legacy_keys() -> Result<()> {
    let root = tempfile::tempdir()?;
    let target = root.path().join("文 bản.txt");
    atomic_write_text(&target, "一\nhai")?;
    atomic_write_text(&target, "ba\n")?;
    assert_eq!(fs::read_to_string(target)?, "ba\n");
    let ini = root.path().join("Studio.conf");
    fs::write(
        &ini,
        "[General]\nappearance=light\ncpu_threads=2\nwindow_geometry=@ByteArray(binary)\n",
    )?;
    let prefs = Preferences::from_qsettings_ini(&ini)?;
    assert_eq!(prefs.appearance.as_deref(), Some("light"));
    assert_eq!(prefs.cpu_threads, Some(2));
    assert_eq!(prefs.legacy["window_geometry"], "@ByteArray(binary)");
    Ok(())
}

#[test]
fn canonical_identity_preserves_python_spaces_unicode_and_exponents() -> Result<()> {
    assert_eq!(
        canonical_json(&json!({"z":[true,null,"一"],"a":1.0,"b":1e-5,"c":1e20}))?,
        "{\"a\": 1.0, \"b\": 1e-05, \"c\": 1e+20, \"z\": [true, null, \"一\"]}"
    );
    Ok(())
}

#[test]
fn project_equality_matches_python_without_losing_large_integer_neighbors() -> Result<()> {
    use douyin_storage::identity::python_value_equal;
    assert!(python_value_equal(
        &json!({"n":1,"zero":-0.0}),
        &json!({"n":1.0,"zero":0.0})
    ));
    assert!(python_value_equal(&json!(true), &json!(1.0)));
    let large: Value = serde_json::from_str("9007199254740993")?;
    assert!(!python_value_equal(&large, &json!(9007199254740992.0)));
    let mut versions = ProjectVersions::new(json!({"n":1}));
    assert_eq!(versions.capture(json!({"n":1.0})).revision, 0);
    Ok(())
}

#[test]
fn hashing_detects_mutation_during_read_and_honors_cancellation() -> Result<()> {
    use douyin_storage::files::file_sha256_with;
    let directory = tempfile::tempdir()?;
    let source = directory.path().join("large.mp4");
    fs::write(&source, vec![1_u8; 2 * 1024 * 1024])?;
    let mut changed = false;
    let result = file_sha256_with(&source, &|| Ok(()), &mut |_, _| {
        if !changed {
            changed = true;
            fs::write(&source, b"changed").unwrap();
        }
    });
    assert!(result.is_err());
    assert!(
        file_sha256_with(
            &source,
            &|| Err(anyhow::anyhow!("cancelled")),
            &mut |_, _| {}
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn expiry_accepts_original_python_iso_calendar_and_week_shapes() -> Result<()> {
    for date in [
        "2099-01-01",
        "20990101",
        "2099-W01-1",
        "2099W011",
        "2099-W01",
        "2099W01",
    ] {
        let mut license = grant("local://a");
        license.expires_on = date.into();
        license.validate()?;
    }
    for date in ["2099-1-1", "2099-13-01", "2099-01", "not-date"] {
        let mut license = grant("local://a");
        license.expires_on = date.into();
        assert!(license.validate().is_err(), "{date}");
    }
    Ok(())
}
