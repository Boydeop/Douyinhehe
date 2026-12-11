//! Stdlib-only original oracle; no F2 import, website or account is involved.
use anyhow::{Result, bail};
use douyin_f2_worker::{Mode, validate_source_url, write_results};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};
fn oracle(script: &str, args: &[&Path]) -> Result<Vec<u8>> {
    let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts/f2_worker.py");
    let python = std::env::var_os("DOUYINHEHE_ORACLE_PYTHON").unwrap_or_else(|| {
        if cfg!(windows) {
            "python".into()
        } else {
            "python3".into()
        }
    });
    let output = Command::new(python)
        .args(["-c", script])
        .arg(source)
        .args(args)
        .output()?;
    if !output.status.success() {
        bail!(
            "Original oracle failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(output.stdout)
}
#[test]
fn source_boundary_matches_original() -> Result<()> {
    let cases = [
        "https://douyin.com/user/a",
        "https://www.douyin.com/user/a?vid=123",
        "https://v.douyin.com/abc",
        "https://v.iesdouyin.com/abc",
        "http://douyin.com/user/a",
        "https://douyin.com.evil/user/a",
        "https://name@douyin.com/user/a",
        "https://:pass@douyin.com/user/a",
        "https://douyin.com:443/user/a",
        "https://douyin.com:0/user/a",
        "https://douyin.com:/user/a",
        "https://douyin.com:-1/user/a",
        "https://douyin.com:65536/user/a",
        "https://douyin.com:xyz/user/a",
        "https://@douyin.com/user/a",
        "https://:@douyin.com/user/a",
        "HTTPS://DOUYIN.COM/user/a",
        "https://douyin.com/User/a",
        "https://douyin.com/user/..",
        "https://douyin.com/user/../video/1",
        "https://douyin.com/user",
        "https://douyin.com/user/",
        "\0 https://douyin.com/user/a",
        "https://douyin.com/us\ter/a",
        "https://douyin.com/user/a\n",
        "https://douyin.com/视频/一",
    ];
    let root = tempfile::tempdir()?;
    let input = root.path().join("urls.json");
    fs::write(&input, serde_json::to_vec(&cases)?)?;
    let data = oracle(
        "import runpy,json,sys; m=runpy.run_path(sys.argv[1]); out=[]\nfor url in json.load(open(sys.argv[2],encoding='utf-8')):\n for mode in ('one','post'):\n  try: m['validate_source_url'](url,mode); out.append(None)\n  except ValueError as e: out.append(str(e))\nprint(json.dumps(out,ensure_ascii=False))",
        &[&input],
    )?;
    let expected: Vec<Option<String>> = serde_json::from_slice(&data)?;
    let actual: Vec<Option<String>> = cases
        .iter()
        .flat_map(|url| {
            [Mode::One, Mode::Post]
                .map(|mode| validate_source_url(url, mode).err().map(|e| e.to_string()))
        })
        .collect();
    assert_eq!(actual, expected);
    Ok(())
}
#[test]
fn manifest_bytes_match_original() -> Result<()> {
    let root = tempfile::tempdir()?;
    let folder = root.path().join("session");
    fs::create_dir_all(folder.join("嵌套"))?;
    for (name, size) in [
        ("z.mp4", 1024),
        ("a.mp4", 2048),
        ("小.mp4", 1023),
        ("UPPER.MP4", 2048),
        ("嵌套/视频😀.mp4", 2048),
        ("嵌套/not.mp3", 2048),
    ] {
        fs::write(folder.join(name), vec![0; size])?;
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(folder.join("a.mp4"), folder.join("inside.mp4"))?;
        fs::write(root.path().join("outside.mp4"), vec![0; 2048])?;
        std::os::unix::fs::symlink(root.path().join("outside.mp4"), folder.join("outside.mp4"))?;
        std::os::unix::fs::symlink(root.path(), folder.join("loop"))?;
    }
    for candidate in [&folder, &root.path().join("missing")] {
        let old = root.path().join("old.json");
        let new = root.path().join("new.json");
        oracle(
            "import runpy,sys,pathlib; m=runpy.run_path(sys.argv[1]); m['write_results'](pathlib.Path(sys.argv[2]),pathlib.Path(sys.argv[3]))",
            &[candidate, &old],
        )?;
        write_results(candidate, &new)?;
        assert_eq!(fs::read(&old)?, fs::read(&new)?);
    }
    Ok(())
}
#[test]
fn capped_scan_leaves_old_manifest_intact() -> Result<()> {
    let root = tempfile::tempdir()?;
    let folder = root.path().join("session");
    fs::create_dir_all(&folder)?;
    for index in 0..5001 {
        fs::write(folder.join(format!("{index}.mp4")), vec![0; 1024])?;
    }
    let result = root.path().join("result.json");
    fs::write(&result, b"old manifest")?;
    let error = write_results(&folder, &result)
        .err()
        .ok_or_else(|| anyhow::anyhow!("Expected scan cap"))?;
    assert_eq!(error.to_string(), "F2 result exceeds 5000 videos");
    assert_eq!(fs::read(&result)?, b"old manifest");
    let original = oracle(
        "import runpy,sys,pathlib; m=runpy.run_path(sys.argv[1])\ntry: m['write_results'](pathlib.Path(sys.argv[2]),pathlib.Path(sys.argv[3]))\nexcept ValueError as e: print(str(e))",
        &[&folder, &result],
    )?;
    assert_eq!(original, b"F2 result exceeds 5000 videos\n");
    assert_eq!(fs::read(&result)?, b"old manifest");
    assert!(
        !fs::read_dir(root.path())?
            .any(|entry| entry.is_ok_and(|v| v.path().extension().is_some_and(|ext| ext == "tmp")))
    );
    Ok(())
}

#[test]
fn argparse_integer_values_match_python() -> Result<()> {
    let values = [
        "50",
        "-0",
        "+1_0",
        "٠٥",
        "１２",
        "  +005\n",
        "99999999999999999999999999999999999999999",
        "1__0",
        "_1",
        "1_",
        "1.0",
        "\u{1c}1",
        "- 1",
        "",
    ];
    let root = tempfile::tempdir()?;
    let input = root.path().join("counts.json");
    fs::write(&input, serde_json::to_vec(&values)?)?;
    let data = oracle(
        "import json,sys; out=[]\nfor text in json.load(open(sys.argv[2],encoding='utf-8')):\n try: out.append(str(int(text)))\n except ValueError: out.append(None)\nprint(json.dumps(out))",
        &[&input],
    )?;
    let expected: Vec<Option<String>> = serde_json::from_slice(&data)?;
    let actual: Vec<Option<String>> = values
        .iter()
        .map(|value| {
            douyin_f2_worker::parse_counts(value)
                .ok()
                .map(|value| value.to_string())
        })
        .collect();
    assert_eq!(actual, expected);
    Ok(())
}

#[test]
fn version_metadata_binds_the_actual_provider() -> Result<()> {
    use sha2::{Digest, Sha256};
    let root = tempfile::tempdir()?;
    let engine = root.path().join("F2Engine.exe");
    fs::write(&engine, b"provider fixture")?;
    assert_eq!(douyin_f2_worker::provider_version(&engine)?, "unknown");
    let metadata = engine.with_extension("version.json");
    fs::write(
        &metadata,
        serde_json::to_vec(
            &serde_json::json!({"version":"0.0.1.7","sha256":format!("{:x}",Sha256::digest(b"provider fixture"))}),
        )?,
    )?;
    assert_eq!(douyin_f2_worker::provider_version(&engine)?, "0.0.1.7");
    fs::write(&engine, b"changed provider")?;
    assert!(douyin_f2_worker::provider_version(&engine).is_err());
    Ok(())
}
