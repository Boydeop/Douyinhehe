#![cfg(feature = "test-fixtures")]
use anyhow::Result;
use std::{fs, process::Command};

#[test]
fn provider_args_and_verified_manifest() -> Result<()> {
    for (mode, count, expect_count) in [
        ("one", "20", false),
        ("post", "0", false),
        ("post", "20", true),
    ] {
        let root = tempfile::tempdir()?;
        let folder = root.path().join("fresh");
        let manifest = root.path().join("result.json");
        let log = root.path().join("args.json");
        let result = Command::new(env!("CARGO_BIN_EXE_DouyinF2Worker"))
            .args([
                "--mode",
                mode,
                "--url",
                "https://www.douyin.com/user/abc",
                "--path",
            ])
            .arg(&folder)
            .arg("--result-file")
            .arg(&manifest)
            .args(["--max-counts", count])
            .env(
                "DOUYINHEHE_F2_ENGINE",
                env!("CARGO_BIN_EXE_F2FixtureEngine"),
            )
            .env("F2_FIXTURE_LOG", &log)
            .output()?;
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(result.stdout, b"provider output inherited\n");
        let args: Vec<String> = serde_json::from_slice(&fs::read(log)?)?;
        assert_eq!(
            &args[..5],
            &[
                "dy",
                "--mode",
                mode,
                "--url",
                "https://www.douyin.com/user/abc"
            ]
        );
        assert_eq!(args[6], dunce::canonicalize(&folder)?.to_string_lossy());
        assert_eq!(args.len(), if expect_count { 9 } else { 7 });
        if expect_count {
            assert_eq!(&args[7..], ["--max-counts", count]);
        }
        let payload: serde_json::Value = serde_json::from_slice(&fs::read(manifest)?)?;
        assert_eq!(
            payload,
            serde_json::json!({"version":1,"files":[format!("频道{}视频.mp4",std::path::MAIN_SEPARATOR)]})
        );
    }
    Ok(())
}

#[test]
fn doctor_failure_and_invalid_requests() -> Result<()> {
    let root = tempfile::tempdir()?;
    let log = root.path().join("args.json");
    let doctor = Command::new(env!("CARGO_BIN_EXE_DouyinF2Worker"))
        .arg("--doctor")
        .env(
            "DOUYINHEHE_F2_ENGINE",
            env!("CARGO_BIN_EXE_F2FixtureEngine"),
        )
        .env("F2_FIXTURE_LOG", &log)
        .output()?;
    assert!(doctor.status.success());
    let args: Vec<String> = serde_json::from_slice(&fs::read(&log)?)?;
    assert_eq!(args, ["dy", "--help"]);
    let manifest = root.path().join("result.json");
    let failed = Command::new(env!("CARGO_BIN_EXE_DouyinF2Worker"))
        .args([
            "--mode",
            "one",
            "--url",
            "https://v.douyin.com/abc",
            "--path",
        ])
        .arg(root.path().join("fresh"))
        .arg("--result-file")
        .arg(&manifest)
        .env(
            "DOUYINHEHE_F2_ENGINE",
            env!("CARGO_BIN_EXE_F2FixtureEngine"),
        )
        .env("F2_FIXTURE_FAIL", "7")
        .output()?;
    assert_eq!(failed.status.code(), Some(7));
    assert!(!manifest.exists());
    let invalid = Command::new(env!("CARGO_BIN_EXE_DouyinF2Worker"))
        .args([
            "--url",
            "http://douyin.com/user/a",
            "--path",
            "unused",
            "--result-file",
            "unused",
        ])
        .env("DOUYINHEHE_F2_ENGINE", "missing-provider")
        .output()?;
    assert_eq!(invalid.status.code(), Some(2));
    assert!(!root.path().join("unused").exists());
    Ok(())
}

#[cfg(target_os = "linux")]
#[test]
fn provider_inherits_worker_process_group() -> Result<()> {
    use std::{
        os::unix::process::CommandExt,
        time::{Duration, Instant},
    };
    let root = tempfile::tempdir()?;
    let started = root.path().join("started");
    let mut worker = Command::new(env!("CARGO_BIN_EXE_DouyinF2Worker"))
        .args([
            "--mode",
            "one",
            "--url",
            "https://v.douyin.com/abc",
            "--path",
        ])
        .arg(root.path().join("fresh"))
        .arg("--result-file")
        .arg(root.path().join("result.json"))
        .env(
            "DOUYINHEHE_F2_ENGINE",
            env!("CARGO_BIN_EXE_F2FixtureEngine"),
        )
        .env("F2_FIXTURE_STARTED", &started)
        .process_group(0)
        .spawn()?;
    let deadline = Instant::now() + Duration::from_secs(5);
    while !started.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    // Kill the entire group before asserting, so a failed assertion cannot leave a
    // fixture provider running. This models the native runtime cancellation owner.
    let pid = fs::read_to_string(&started);
    let group = pid
        .as_ref()
        .ok()
        .and_then(|pid| fs::read_to_string(format!("/proc/{pid}/stat")).ok())
        .and_then(|s| {
            s.rsplit_once(')')
                .and_then(|(_, s)| s.split_whitespace().nth(2).map(str::to_owned))
        });
    let status = Command::new("/bin/kill")
        .args(["-TERM", "--", &format!("-{}", worker.id())])
        .status()?;
    assert!(status.success());
    let exited = worker.wait()?;
    assert!(!exited.success());
    let pid = pid?;
    assert_eq!(group, Some(worker.id().to_string()));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match fs::read_to_string(format!("/proc/{pid}/stat")) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Ok(stat)
                if stat
                    .rsplit_once(')')
                    .is_some_and(|(_, tail)| tail.trim_start().starts_with('Z')) =>
            {
                break;
            }
            _ if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => anyhow::bail!("Provider survived process-group cancellation"),
        }
    }
    assert!(!root.path().join("result.json").exists());
    Ok(())
}

#[test]
fn malformed_ipv6_is_rejected_before_provider_or_directory_creation() -> Result<()> {
    let root = tempfile::tempdir()?;
    let folder = root.path().join("unused");
    let manifest = root.path().join("result.json");
    let result = Command::new(env!("CARGO_BIN_EXE_DouyinF2Worker"))
        .args(["--mode", "one", "--url", "https://[bad/user/a", "--path"])
        .arg(&folder)
        .arg("--result-file")
        .arg(&manifest)
        .env("DOUYINHEHE_F2_ENGINE", "missing-provider")
        .output()?;
    assert_eq!(result.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&result.stderr).contains("Invalid IPv6 URL"));
    assert!(!folder.exists());
    assert!(!manifest.exists());
    Ok(())
}
