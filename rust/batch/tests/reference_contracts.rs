//! Characterization against values/preimages computed by unchanged Python,
//! plus lifecycle tests derived from its existing batch acceptance tests.
use douyin_batch::{
    BatchItem, create_local_manifest, enqueue_manifest, job_key, parse_manifest_row, read_manifest,
    run_queue, safe_output_path,
};
use douyin_media::MediaContext;
use douyin_runtime::CancelToken;
use douyin_storage::{DataError, Store};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

fn fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/original-manifest.json"))
        .expect("original-computed JSON fixture")
}
fn canonical(path: &Path) -> PathBuf {
    let path = std::fs::canonicalize(path).unwrap();
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix("\\\\?\\UNC\\") {
            return PathBuf::from(format!("\\\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix("\\\\?\\") {
            return PathBuf::from(rest);
        }
    }
    path
}
fn seed(root: &Path, golden: &Value) -> PathBuf {
    let base = root.join("inputs");
    std::fs::create_dir_all(&base).unwrap();
    let bytes: Vec<u8> = serde_json::from_value(golden["video_bytes"].clone()).unwrap();
    std::fs::write(base.join("video.mp4"), bytes).unwrap();
    std::fs::write(
        root.join("字幕.srt"),
        golden["subtitle_text"].as_str().unwrap(),
    )
    .unwrap();
    canonical(&base)
}
fn rebase_payload(mut value: Value, base: &Path) -> Value {
    value["file"] = json!(base.join("video.mp4"));
    if !value["subtitle"].is_null() {
        value["subtitle"] = json!(base.join("../字幕.srt"));
    }
    value
}
fn media(context: &MediaContext, target: &Path) {
    let status = std::process::Command::new(&context.ffmpeg)
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:s=64x64:r=5:d=0.3",
            "-c:v",
            "mpeg4",
        ])
        .arg(target)
        .status()
        .unwrap();
    assert!(status.success(), "real synthetic source must be created");
}

#[test]
fn manifest_normalization_matches_original_computed_cases() {
    let golden = fixture();
    let temporary = tempfile::tempdir().unwrap();
    let base = seed(temporary.path(), &golden);
    let mut differences = Vec::new();
    for case in golden["rows"].as_array().unwrap() {
        let actual = parse_manifest_row(&case["input"], &base);
        let expected = &case["answer"];
        let failure = match actual {
            Ok(item) if expected["ok"] == true => {
                let payload = item.payload().unwrap();
                let target = rebase_payload(expected["payload"].clone(), &base);
                (payload != target).then(|| {
                    format!(
                        "{} payload differs: actual={payload} expected={target}",
                        case["name"]
                    )
                })
            }
            Err(error) if expected["ok"] == false => {
                let kind = error
                    .downcast_ref::<DataError>()
                    .map(|e| e.kind)
                    .unwrap_or("non-DataError");
                (error.to_string() != expected["message"].as_str().unwrap()
                    || kind != expected["kind"].as_str().unwrap())
                .then(|| format!("{} error differs: {kind}: {error}", case["name"]))
            }
            other => Some(format!(
                "{} success/error differs: {other:?}; original={expected}",
                case["name"]
            )),
        };
        if let Some(failure) = failure {
            differences.push(failure);
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn job_identity_preserves_relative_subtitle_and_mask_order() {
    let golden = fixture();
    let temporary = tempfile::tempdir().unwrap();
    let base = seed(temporary.path(), &golden);
    let case = &golden["key_case"];
    let item = parse_manifest_row(&case["input"], &base).unwrap();
    assert_eq!(
        item.payload().unwrap(),
        rebase_payload(case["payload"].clone(), &base)
    );
    let original_preimage = case["preimage"].as_str().unwrap();
    // Preserve the original's exact JSON bytes. Only relocate the two actual
    // filesystem paths; never derive the expectation from the new serializer.
    let preimage = original_preimage
        .replace(
            &serde_json::to_string(golden["file"].as_str().unwrap()).unwrap(),
            &serde_json::to_string(&base.join("video.mp4")).unwrap(),
        )
        .replace(
            &serde_json::to_string(golden["subtitle"].as_str().unwrap()).unwrap(),
            &serde_json::to_string(&base.join("../字幕.srt")).unwrap(),
        );
    let expected = format!("{:x}", Sha256::digest(preimage.as_bytes()));
    assert_eq!(
        job_key(&item, &CancelToken::new(), &mut |_| {}).unwrap(),
        expected
    );
}

#[test]
fn non_array_json_uses_original_vietnamese_row_count_error() {
    let temporary = tempfile::tempdir().unwrap();
    let manifest = temporary.path().join("wrong.json");
    for source in ["{}", "123", "null", "[]"] {
        std::fs::write(&manifest, source).unwrap();
        let error = read_manifest(&manifest, 500).unwrap_err();
        assert_eq!(error.to_string(), "Cần 1 đến 500 dòng dữ liệu.");
    }
}

#[test]
fn legacy_payload_defaults_and_unique_allocation_preserve_inputs() {
    let temporary = tempfile::tempdir().unwrap();
    let source = temporary.path().join("video.mp4");
    std::fs::write(&source, b"original").unwrap();
    let payload =
        json!({"file":source,"original_url":"local://source","commercial":true,"derivative":true});
    let item = BatchItem::from_payload(&payload).unwrap();
    assert_eq!(item.contrast, 1.0);
    assert_eq!(item.saturation, 1.0);
    assert_eq!(item.trim_end, None);
    assert_eq!(item.creator, "");
    assert_eq!(item.fit, "crop");
    let old = temporary.path().join("video_edited.mp4");
    std::fs::write(&old, b"old output").unwrap();
    let mut allocated = HashSet::new();
    let next = safe_output_path(temporary.path(), &source, &mut allocated).unwrap();
    let following = safe_output_path(temporary.path(), &source, &mut allocated).unwrap();
    assert_eq!(next.file_name().unwrap(), "video_edited_2.mp4");
    assert_eq!(following.file_name().unwrap(), "video_edited_3.mp4");
    assert_eq!(std::fs::read(&old).unwrap(), b"old output");
    assert_eq!(std::fs::read(&source).unwrap(), b"original");
}

#[test]
fn rights_are_checked_before_creating_or_replacing_manifest() {
    let temporary = tempfile::tempdir().unwrap();
    let manifest = temporary.path().join("existing.json");
    std::fs::write(&manifest, b"user data").unwrap();
    let error = create_local_manifest(
        &temporary.path().join("absent"),
        &manifest,
        false,
        "",
        &CancelToken::new(),
        &mut |_| {},
    )
    .unwrap_err();
    assert_eq!(
        error.downcast_ref::<DataError>().unwrap().kind,
        "PermissionError"
    );
    assert_eq!(std::fs::read(&manifest).unwrap(), b"user data");
    let target = temporary.path().join("new-parent/manifest.json");
    assert!(
        create_local_manifest(
            temporary.path(),
            &target,
            false,
            "",
            &CancelToken::new(),
            &mut |_| {}
        )
        .is_err()
    );
    assert!(!target.parent().unwrap().exists());
}

#[test]
fn render_claim_lease_fences_old_owner_and_cancellation_releases_pending() {
    let temporary = tempfile::tempdir().unwrap();
    let golden = fixture();
    let base = seed(temporary.path(), &golden);
    let manifest = temporary.path().join("manifest.json");
    std::fs::write(&manifest,serde_json::to_vec(&json!([{"file":base.join("video.mp4"),"original_url":"local://source","commercial":true,"derivative":true}])).unwrap()).unwrap();
    let store = Store::open(temporary.path().join("state.db")).unwrap();
    assert_eq!(
        enqueue_manifest(&store, &manifest, &CancelToken::new(), &mut |_| {}).unwrap(),
        (1, 0)
    );
    let first = store.claim_next_render().unwrap().unwrap();
    let id = first["id"].as_i64().unwrap();
    let owner = first["owner_token"].as_str().unwrap();
    assert_eq!(store.recover_interrupted_renders().unwrap(), 0);
    assert!(
        store
            .finish_render(id, "wrong.mp4", "", "wrong-owner")
            .is_err()
    );
    store.release_render(id, owner).unwrap();
    let second = store.claim_next_render().unwrap().unwrap();
    assert_ne!(second["owner_token"], first["owner_token"]);
    assert!(!store.heartbeat_render(id, owner).unwrap());
    store
        .release_render(id, second["owner_token"].as_str().unwrap())
        .unwrap();
    assert_eq!(store.render_counts().unwrap(), json!({"pending":1}));
}

#[test]
fn failed_render_retry_cancel_and_orphan_output_recovery_preserve_source() {
    let temporary = tempfile::tempdir().unwrap();
    let context = MediaContext::discover()
        .expect("FFmpeg and FFprobe are required by the project's real-media acceptance tests");
    let source = temporary.path().join("video.mp4");
    media(&context, &source);
    let original = std::fs::read(&source).unwrap();
    let manifest = temporary.path().join("manifest.json");
    std::fs::write(&manifest,serde_json::to_vec(&json!([{"file":source,"original_url":"local://source","commercial":true,"derivative":true,"saturation":0}])).unwrap()).unwrap();
    let store = Store::open(temporary.path().join("state.db")).unwrap();
    enqueue_manifest(&store, &manifest, &CancelToken::new(), &mut |_| {}).unwrap();
    let output = temporary.path().join("output");
    let mut unavailable = context.clone();
    unavailable.ffmpeg = temporary.path().join("missing-ffmpeg");
    assert_eq!(
        run_queue(&store, &unavailable, &output, 1, &mut |_| {}).unwrap(),
        json!({"done":0,"failed":1,"pending":0})
    );
    assert_eq!(store.retry_failed_renders().unwrap(), 1);
    let cancel = CancelToken::new();
    let mut cancelled = context.clone();
    cancelled.cancel = cancel.clone();
    assert!(run_queue(&store, &cancelled, &output, 1, &mut |_| cancel.cancel()).is_err());
    assert_eq!(store.render_counts().unwrap(), json!({"pending":1}));
    assert_eq!(store.recover_interrupted_renders().unwrap(), 0);
    let rows = store.render_jobs(1, 0, "pending").unwrap();
    let key = rows[0]["job_key"].as_str().unwrap();
    let name = format!("video_{}", &key[..10]);
    let orphan = output.join(format!("{name}.mp4"));
    std::fs::write(&orphan, b"previous attempt output").unwrap();
    assert_eq!(
        run_queue(&store, &context, &output, 1, &mut |_| {}).unwrap(),
        json!({"done":1,"failed":0,"pending":0})
    );
    assert_eq!(std::fs::read(&orphan).unwrap(), b"previous attempt output");
    assert_eq!(std::fs::read(&source).unwrap(), original);
    let exported = output.join(format!("{name}_edited.mp4"));
    assert!(exported.is_file());
    let sidecar: Value =
        serde_json::from_slice(&std::fs::read(exported.with_extension("provenance.json")).unwrap())
            .unwrap();
    assert_eq!(
        sidecar["source_sha256"],
        format!("{:x}", Sha256::digest(&original))
    );
    assert_eq!(store.render_counts().unwrap(), json!({"done":1}));
}
