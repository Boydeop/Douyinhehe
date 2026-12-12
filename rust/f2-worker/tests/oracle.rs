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
    // Oracle JSON is UTF-8 on every host, independent of Windows console codepage.
    let output = Command::new(python)
        .env("PYTHONIOENCODING", "utf-8")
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
        "import runpy,sys,pathlib; m=runpy.run_path(sys.argv[1])\ntry: m['write_results'](pathlib.Path(sys.argv[2]),pathlib.Path(sys.argv[3]))\nexcept ValueError as e: sys.stdout.buffer.write((str(e)+'\\n').encode('utf-8'))",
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

#[test]
fn bracketed_authority_errors_match_stable_original() -> Result<()> {
    let cases = [
        "https://[bad/user/a",
        "https://bad]/user/a",
        "http://[bad/user/a",
        "//[bad/user/a",
        "1https://[bad/user/a",
        "https://[bad]/user/a",
        "https://[::bad]/user/a",
        "https://[127.0.0.1]/user/a",
        "https://[v1.bad]/user/a",
        "https://[v.bad]/user/a",
        "https://[vABC.中]/user/a",
        "https://[V1.bad]/user/a",
        "https://[::1%scope]/user/a",
        "https://[::1%]/user/a",
        "https://[::1%x%y]/user/a",
        "https://[127.0.0.1%scope]/user/a",
        "https://prefix[::1]/user/a",
        "https://[::1]tail/user/a",
        "https://[]@douyin.com/user/a",
        "https://[\u{b}]/user/a",
        "https://[quote's]/user/a",
        "https://[quote'\"s]/user/a",
        "https://[::1]:bad/user/a",
        "https://[::1]:-1/user/a",
        "https://[::1]:65536/user/a",
        "https://[::1]:0/user/a",
        "https://[::1]:/user/a",
        "https://::1/user/a",
        "https://douyin.com:bad:80/user/a",
    ];
    let root = tempfile::tempdir()?;
    let input = root.path().join("ipv6.json");
    fs::write(&input, serde_json::to_vec(&cases)?)?;
    let data = oracle(
        "import runpy,json,sys; m=runpy.run_path(sys.argv[1]); out=[]\ndef call(url,mode):\n try: m['validate_source_url'](url,mode); return None\n except ValueError as e: return str(e)\nfor url in json.load(open(sys.argv[2],encoding='utf-8')):\n for mode in ('one','post'):\n  first,second=call(url,mode),call(url,mode)\n  assert first==second\n  out.append(first)\nprint(json.dumps(out,ensure_ascii=False))",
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
fn nfkc_authority_error_order_matches_stable_original() -> Result<()> {
    let mut cases = Vec::new();
    for delimiter in ['／', '？', '＃', '＠', '：', '℀'] {
        for prefix in ["https://", "http://", "//"] {
            cases.push(format!("{prefix}douyin.com{delimiter}example/user/a"));
            cases.push(format!("{prefix}name{delimiter}x@douyin.com/user/a"));
        }
    }
    cases.extend(
        [
            "https://[bad／/user/a",
            "https://[bad]／/user/a",
            "https://ＤＯＵＹＩＮ.com/user/a",
            "https://dy.com/user/／",
            "https://name＠x@douyin.com:bad/user/a",
        ]
        .map(String::from),
    );
    let root = tempfile::tempdir()?;
    let input = root.path().join("nfkc.json");
    fs::write(&input, serde_json::to_vec(&cases)?)?;
    let data = oracle(
        "import runpy,json,sys; m=runpy.run_path(sys.argv[1]); out=[]\ndef call(url,mode):\n try: m['validate_source_url'](url,mode); return None\n except ValueError as e: return str(e)\nfor url in json.load(open(sys.argv[2],encoding='utf-8')):\n for mode in ('one','post'):\n  first,second=call(url,mode),call(url,mode)\n  assert first==second\n  out.append(first)\nprint(json.dumps(out,ensure_ascii=False))",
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
