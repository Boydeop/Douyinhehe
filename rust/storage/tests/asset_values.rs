use anyhow::Result;
use douyin_storage::{DataError, assets::AssetRef};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn native_asset_value(input: &Value) -> Result<Value> {
    match AssetRef::from_json(input) {
        Ok(value) => Ok(serde_json::json!({"ok":value.to_json()?})),
        Err(error) => {
            let error = error
                .downcast_ref::<DataError>()
                .ok_or_else(|| anyhow::anyhow!("Unexpected error category: {error}"))?;
            Ok(serde_json::json!({"error":{"kind":error.kind,"message":error.message}}))
        }
    }
}

fn fresh_original(frozen: &[Value]) -> Result<(Vec<Value>, PathBuf)> {
    use sha2::{Digest, Sha256};
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let base = std::env::var_os("RUNNER_TEMP")
        .map(PathBuf::from)
        .map(|path| path.join("core-contract-evidence/storage-assets"))
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("target/asset-oracle-evidence")
        });
    fs::create_dir_all(&base)?;
    let evidence = tempfile::Builder::new()
        .prefix("asset-values-")
        .tempdir_in(base)?
        .keep();
    eprintln!("Asset oracle evidence retained at {}", evidence.display());
    let python = std::env::var_os("DOUYINHEHE_REFERENCE_PYTHON").unwrap_or_else(|| "python".into());
    let mut imports = vec![root.join("src")];
    if let Some(existing) = std::env::var_os("PYTHONPATH") {
        imports.extend(std::env::split_paths(&existing));
    }
    let pythonpath = std::env::join_paths(imports)?;
    let command = || {
        let mut command = Command::new(&python);
        command
            .env("PYTHONPATH", &pythonpath)
            .env("PYTHONUTF8", "1");
        command
    };
    let metadata=command().args(["-c",r#"import json,sys,platform; import douyinhehe.assets as assets; import douyinhehe.file_ops as file_ops; print(json.dumps({'version':sys.version,'version_info':list(sys.version_info[:2]),'executable':sys.executable,'platform':platform.platform(),'assets_module':assets.__file__,'file_ops_module':file_ops.__file__,'utf8_mode':sys.flags.utf8_mode}))"#]).output()?;
    fs::write(
        evidence.join("python-metadata.stdout.txt"),
        &metadata.stdout,
    )?;
    fs::write(
        evidence.join("python-metadata.stderr.txt"),
        &metadata.stderr,
    )?;
    anyhow::ensure!(
        metadata.status.success(),
        "Python metadata probe failed; see {}",
        evidence.display()
    );
    let metadata: Value = serde_json::from_slice(&metadata.stdout)?;
    anyhow::ensure!(
        metadata["version_info"] == serde_json::json!([3, 12]),
        "Reference requires setup-python3.12; got {metadata}; evidence {}",
        evidence.display()
    );
    for (key, relative) in [
        ("assets_module", "src/douyinhehe/assets.py"),
        ("file_ops_module", "src/douyinhehe/file_ops.py"),
    ] {
        let actual = metadata[key]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("Missing module path in {metadata}"))?;
        anyhow::ensure!(
            fs::canonicalize(actual)? == fs::canonicalize(root.join(relative))?,
            "Oracle imported a different source module: {actual}"
        );
    }
    let mut hashes = serde_json::Map::new();
    for relative in [
        "rust/reference/storage_assets_oracle.py",
        "src/douyinhehe/assets.py",
        "src/douyinhehe/file_ops.py",
        "rust/storage/tests/fixtures/asset-values.json",
        "rust/storage/src/assets.rs",
        "rust/storage/src/files.rs",
        "rust/storage/src/python_values.rs",
    ] {
        hashes.insert(
            relative.into(),
            Value::String(format!(
                "{:x}",
                Sha256::digest(fs::read(root.join(relative))?)
            )),
        );
    }
    fs::write(
        evidence.join("provenance.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "schema":"douyinhehe/storage-assets-platform-oracle@1","python":metadata,"working_directory":std::env::current_dir()?,
            "source_sha256":hashes,"github_sha":std::env::var("GITHUB_SHA").ok(),"github_run_id":std::env::var("GITHUB_RUN_ID").ok(),
            "frozen_input_count":frozen.len(),"serialization_environment":{"PYTHONUTF8":"1"},
            "comparison":"two stable unchanged original runs, exact native value/error comparison; frozen inputs unchanged"
        }))?,
    )?;
    let oracle = root.join("rust/reference/storage_assets_oracle.py");
    let mut recordings = Vec::new();
    for index in 0..2 {
        let output = evidence.join(format!("original-{index}.json"));
        let process = command().arg(&oracle).arg(&output).output()?;
        fs::write(
            evidence.join(format!("original-{index}.stdout.txt")),
            &process.stdout,
        )?;
        fs::write(
            evidence.join(format!("original-{index}.stderr.txt")),
            &process.stderr,
        )?;
        anyhow::ensure!(
            process.status.success(),
            "Unchanged original oracle failed on run{index}; see {}",
            evidence.display()
        );
        let cases: Vec<Value> = serde_json::from_slice(&fs::read(output)?)?;
        anyhow::ensure!(
            cases.len() == frozen.len(),
            "Oracle changed case count from{} to{}; evidence {}",
            frozen.len(),
            cases.len(),
            evidence.display()
        );
        for (case_index, (actual, old)) in cases.iter().zip(frozen).enumerate() {
            anyhow::ensure!(
                actual["input"] == old["input"],
                "Original generator input{case_index} changed from frozen fixture; evidence {}",
                evidence.display()
            );
        }
        recordings.push(cases);
    }
    anyhow::ensure!(
        recordings[0] == recordings[1],
        "Unchanged original is unstable across two runs; evidence {}",
        evidence.display()
    );
    Ok((recordings.remove(0), evidence))
}

#[test]
fn asset_values_match_original_python_coercions() -> Result<()> {
    let cases: Vec<Value> = serde_json::from_str(include_str!("fixtures/asset-values.json"))?;
    let fresh =
        if cfg!(windows) || std::env::var_os("DOUYINHEHE_VERIFY_FRESH_ASSET_ORACLE").is_some() {
            Some(fresh_original(&cases)?)
        } else {
            None
        };
    let native: Vec<Value> = cases
        .iter()
        .map(|case| native_asset_value(&case["input"]))
        .collect::<Result<_>>()?;
    if let Some((_, evidence)) = &fresh {
        fs::write(
            evidence.join("native.json"),
            serde_json::to_vec_pretty(&native)?,
        )?;
    }
    for (index, case) in cases.iter().enumerate() {
        let actual = &native[index];
        let mut expected = case["expected"].clone();
        // Relative Path.resolve results differ only by test-process cwd. Keep
        // the original input and path suffix, rebasing the captured cwd prefix.
        if let (Some(original), Some(path)) = (
            case["working_directory"].as_str(),
            expected["ok"]["path"].as_str(),
        ) && case["input"]["path"]
            .as_str()
            .is_some_and(|path| !std::path::Path::new(path).is_absolute())
        {
            if let Ok(suffix) = std::path::Path::new(path).strip_prefix(original) {
                expected["ok"]["path"] = serde_json::json!(std::env::current_dir()?.join(suffix));
            } else if case["input"]["path"] == "../relative.wav" {
                expected["ok"]["path"] = serde_json::json!(
                    std::env::current_dir()?
                        .parent()
                        .unwrap()
                        .join("relative.wav")
                );
            }
        }
        let expected = if cfg!(windows) {
            fresh
                .as_ref()
                .ok_or_else(|| {
                    anyhow::anyhow!("Windows requires the two fresh original recordings")
                })?
                .0[index]["expected"]
                .clone()
        } else {
            expected
        };
        assert_eq!(
            *actual, expected,
            "original asset conversion case{index}: {}",
            case["input"]
        );
        if let Some((recorded, evidence)) = &fresh {
            assert_eq!(
                *actual,
                recorded[index]["expected"],
                "platform-fresh original asset conversion case{index}: {}; two unchanged original recordings/native output/provenance at {}",
                case["input"],
                evidence.display()
            );
        }
    }
    Ok(())
}
