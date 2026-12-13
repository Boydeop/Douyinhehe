use anyhow::Result;
use douyin_devtools::{Scratch, check, history};
use douyin_storage::Store;
use serde_json::Value;
use std::{collections::BTreeSet, fs, path::Path, process::Command};

fn shape(expected: &Value, actual: &Value, path: &str) {
    match expected {
        Value::Object(fields) => {
            let actual_fields = actual
                .as_object()
                .unwrap_or_else(|| panic!("{path} must be an object"));
            let expected_keys: BTreeSet<_> = fields.keys().collect();
            let actual_keys: BTreeSet<_> = actual_fields
                .keys()
                .filter(|key| key.as_str() != "_measurement")
                .collect();
            assert_eq!(expected_keys, actual_keys, "{path} result fields");
            for (key, value) in fields {
                shape(value, &actual[key], &format!("{path}.{key}"));
            }
        }
        Value::Array(items) => {
            let actual = actual
                .as_array()
                .unwrap_or_else(|| panic!("{path} must be an array"));
            assert_eq!(items.len(), actual.len(), "{path} sample count");
            for (index, (expected, actual)) in items.iter().zip(actual).enumerate() {
                shape(expected, actual, &format!("{path}[{index}]"));
            }
        }
        Value::Number(_) => assert!(
            actual.is_number(),
            "{path} must contain a real measured number"
        ),
        Value::String(_) => assert!(actual.is_string(), "{path} must contain a string"),
        other => assert_eq!(other, actual, "{path}"),
    }
}

fn run_benchmark(executable: &str, fixture: &str) -> Result<(tempfile::TempDir, Value)> {
    let root = tempfile::tempdir()?;
    // These names deliberately collide with original script destinations. Native
    // helpers must keep all generated databases/downloads in their own new run.
    fs::write(root.path().join("sources.db"), b"pre-existing database")?;
    fs::write(root.path().join("products.db"), b"pre-existing products")?;
    fs::create_dir(root.path().join("downloads"))?;
    fs::write(
        root.path().join("downloads/personal.mp4"),
        b"pre-existing video",
    )?;
    let output = Command::new(executable)
        .arg("--output-dir")
        .arg(root.path())
        .env("PATH", root.path().join("empty-executable-search-path"))
        .env_remove("PYTHONPATH")
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let result: Value = serde_json::from_slice(&fs::read(root.path().join("results.json"))?)?;
    assert!(String::from_utf8(output.stdout)?.contains("Results:"));
    let reference: Value = serde_json::from_str(fixture)?;
    shape(&reference, &result, "results");
    assert_eq!(result["_measurement"]["engine"], "native Rust");
    assert!(
        result["_measurement"]["memory"]
            .as_str()
            .unwrap()
            .contains("not Python tracemalloc")
    );
    let work = Path::new(result["_measurement"]["scratch_workdir"].as_str().unwrap());
    assert!(work.starts_with(fs::canonicalize(root.path())?) && work != root.path());
    assert_eq!(
        fs::read(root.path().join("sources.db"))?,
        b"pre-existing database"
    );
    assert_eq!(
        fs::read(root.path().join("products.db"))?,
        b"pre-existing products"
    );
    assert_eq!(
        fs::read(root.path().join("downloads/personal.mp4"))?,
        b"pre-existing video"
    );
    Ok((root, result))
}

#[test]
fn history_cli_runs_actual_discovery_store_and_count_workloads() -> Result<()> {
    let (_root, result) = run_benchmark(
        env!("CARGO_BIN_EXE_benchmark_history_discovery"),
        include_str!("../evidence/original-run1/history_discovery.json"),
    )?;
    for sample in result["history"].as_array().unwrap() {
        assert_eq!(sample["examined_files"], 20002);
    }
    for sample in result["session-results"].as_array().unwrap() {
        assert_eq!(sample["examined_files"], 1);
    }
    assert_eq!(result["sources_all"]["rows"], 10000);
    assert_eq!(result["sources_page"]["rows"], 51);
    let work = Path::new(result["_measurement"]["scratch_workdir"].as_str().unwrap());
    let store = Store::open(work.join("sources.db"))?;
    assert_eq!(store.pending_render_count()?, 500);
    assert_eq!(store.render_counts()?["done"], 9500);
    Ok(())
}

#[test]
fn overlay_cli_measures_real_concurrency_paging_and_cache_reuse() -> Result<()> {
    let (_root, result) = run_benchmark(
        env!("CARGO_BIN_EXE_benchmark_overlay_queries"),
        include_str!("../evidence/original-run1/overlay_queries.json"),
    )?;
    for concurrency in [1, 4] {
        for sample in result[format!("schemas_{concurrency}")].as_array().unwrap() {
            assert_eq!(sample["calls"], 20);
            assert_eq!(sample["peak"], concurrency);
        }
    }
    assert_eq!(result["products_all"]["rows"], 10000);
    assert_eq!(result["products_page"]["rows"], 51);
    let cold = result["layout_cold"]["font_loads"].as_u64().unwrap();
    let fonts = result["layout_reuse_fonts"]["font_loads"].as_u64().unwrap();
    let layout = result["layout_reuse_layout"]["font_loads"]
        .as_u64()
        .unwrap();
    assert!(cold > fonts && fonts > 0 && layout > 0 && layout <= fonts);
    assert!(result["receipts_sync"]["submit_seconds"].as_f64().unwrap() >= 0.15);
    assert!(result["receipts_async"]["ticks"].as_u64().unwrap() > 5);
    Ok(())
}

#[test]
fn task_cli_measures_real_output_progress_schema_cache_and_project_save() -> Result<()> {
    let (_root, result) = run_benchmark(
        env!("CARGO_BIN_EXE_benchmark_task_resources"),
        include_str!("../evidence/original-run1/task_resources.json"),
    )?;
    for sample in result["communicate"].as_array().unwrap() {
        assert_eq!(sample["returned_bytes"], 16777216);
    }
    for sample in result["bounded"].as_array().unwrap() {
        assert_eq!(sample["returned_bytes"], 2097152);
    }
    assert_eq!(result["progress_burst"]["reports"], 10000);
    assert_eq!(result["progress_burst"]["last"], "9999");
    assert_eq!(result["schema_cold"]["rpc_count"], 20);
    assert_eq!(result["schema_warm"]["rpc_count"], 0);
    assert_eq!(result["schema_force"]["rpc_count"], 20);
    assert!(
        result["project_snapshot_500"]["json_bytes"]
            .as_u64()
            .unwrap()
            > 100000
    );
    assert!(
        result["slow_project_async"]["timer_ticks"]
            .as_u64()
            .unwrap()
            > 5
    );
    let artifact = Path::new(
        result["_measurement"]["methods"]["project"]["project_artifact"]
            .as_str()
            .unwrap(),
    );
    let saved: Value = serde_json::from_slice(&fs::read(artifact)?)?;
    assert_eq!(saved["clips"].as_array().unwrap().len(), 500);
    let exports = Path::new(saved["output_folder"].as_str().unwrap());
    assert_eq!(exports, artifact.parent().unwrap().join("renders"));
    Ok(())
}

#[test]
fn original_two_runs_have_the_same_result_contracts() -> Result<()> {
    for (first, second) in [
        (
            include_str!("../evidence/original-run1/history_discovery.json"),
            include_str!("../evidence/original-run2/history_discovery.json"),
        ),
        (
            include_str!("../evidence/original-run1/overlay_queries.json"),
            include_str!("../evidence/original-run2/overlay_queries.json"),
        ),
        (
            include_str!("../evidence/original-run1/task_resources.json"),
            include_str!("../evidence/original-run2/task_resources.json"),
        ),
    ] {
        shape(
            &serde_json::from_str(first)?,
            &serde_json::from_str(second)?,
            "original",
        );
    }
    Ok(())
}

#[test]
fn history_workload_counts_match_seeded_small_fixture() -> Result<()> {
    let root = tempfile::tempdir()?;
    let scratch = Scratch::create(Some(root.path()), "small-history")?;
    let results = history::workload(&scratch, 100, 2)?;
    assert_eq!(results["history"][0]["examined_files"], 202);
    assert_eq!(results["session-results"][1]["examined_files"], 1);
    let store = Store::open(scratch.work.join("sources.db"))?;
    assert_eq!(store.render_counts()?["done"], 95);
    assert_eq!(store.pending_render_count()?, 5);
    Ok(())
}

#[test]
fn annotations_keep_unicode_tail_bound_and_escape_github_protocol() {
    let output = "old-prefix".to_owned() + &"😀".repeat(12000) + "%\r\n";
    let rows = check::annotations(&output);
    assert_eq!(rows.len(), 3);
    assert!(!rows.join("").contains("old-prefix"));
    assert!(rows.last().unwrap().ends_with("%25%0D%0A"));
    assert!(
        rows.iter()
            .all(|row| !row.contains('\n') && !row.contains('\r'))
    );
}

#[test]
fn ci_wrapper_executes_command_and_propagates_exit_and_failure_annotations() -> Result<()> {
    let child = env!("CARGO_BIN_EXE_benchmark_task_resources");
    for code in [0, 7] {
        let output = Command::new(env!("CARGO_BIN_EXE_ci_check"))
            .args([child, "--fixture-check", &code.to_string()])
            .output()?;
        assert_eq!(output.status.code(), Some(code));
        let stdout = String::from_utf8(output.stdout)?;
        assert!(stdout.contains("stdout100%") && stdout.contains("stderr\r\n"));
        assert_eq!(
            stdout.contains("::error title=Native check failure::"),
            code != 0
        );
        if code != 0 {
            assert!(stdout.contains("stdout100%25%0A") && stdout.contains("stderr%0D%0A"));
        }
    }
    let missing = Command::new(env!("CARGO_BIN_EXE_ci_check"))
        .arg("douyin-deliberately-missing-check-command")
        .output()?;
    assert_eq!(missing.status.code(), Some(2));
    Ok(())
}
