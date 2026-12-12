#[cfg(unix)]
use douyin_runtime::{CancelToken, ProcessSpec, run_process};
use douyin_runtime::{
    JobEvent, JobState, LatestRequest, Resource, Runtime, RuntimeError,
    logging::{EventLog, redact},
};
use std::{
    thread,
    time::{Duration, Instant},
};

#[test]
fn privacy_redaction_keeps_useful_context_and_removes_secrets() {
    let text = "Cookie: abc123\nAuthorization: Bearer abcdefghijkl\nhttps://douyin.com/?share_token=secrethere&vid=42 api_key='abcdefgh' msToken=longtoken";
    let value = redact(text, &[]);
    for secret in [
        "abc123",
        "abcdefghijkl",
        "secrethere",
        "abcdefgh",
        "longtoken",
    ] {
        assert!(!value.contains(secret));
    }
    assert!(value.contains("vid=42"));
    for original in [
        "api_key\u{1c}=\u{1c}private123",
        "APİ_KEY=private123",
        "sessıonıd=private123",
        "https://douyin.com/?sıgnature=private123",
    ] {
        assert!(
            !redact(original, &[]).contains("private123"),
            "{original:?}"
        );
    }
    let directory = tempfile::tempdir().expect("test temp directory");
    let log = EventLog::new(directory.path());
    log.write("test", text).expect("write log");
    assert!(log.export(&log.path).is_err());
    log.export(&directory.path().join("export.jsonl"))
        .expect("export");
}

#[test]
fn a_late_result_cannot_become_current_again() {
    let mut latest = LatestRequest::default();
    let a = latest.begin();
    let b = latest.begin();
    assert!(latest.current(b));
    assert!(!latest.current(a));
}

#[test]
fn a_single_progress_update_flushes_while_the_worker_is_waiting() {
    let runtime = Runtime::new();
    let (reported, received) = std::sync::mpsc::channel();
    let id = runtime
        .submit("waiting", Resource::General, move |context| {
            context.report("one update");
            reported
                .send(())
                .map_err(|e| RuntimeError::Failed(e.to_string()))?;
            while !context.cancel.is_cancelled() {
                thread::sleep(Duration::from_millis(5));
            }
            Ok(serde_json::Value::Null)
        })
        .expect("submit");
    received
        .recv_timeout(Duration::from_secs(1))
        .expect("report");
    thread::sleep(Duration::from_millis(170));
    assert!(runtime.drain_events().iter().any(|event| matches!(event,JobEvent::Progress{id: job,message} if job == &id && message == "one update")));
    assert_eq!(
        runtime
            .records()
            .expect("records")
            .iter()
            .find(|row| row.id == id)
            .expect("record")
            .progress,
        "one update"
    );
    runtime.cancel(&id);
    let deadline = Instant::now() + Duration::from_secs(1);
    while runtime.active() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        runtime
            .records()
            .expect("records")
            .iter()
            .find(|row| row.id == id)
            .expect("done")
            .progress,
        "one update"
    );
    runtime.callback_failed(&id, "api_key=abcdefgh");
    let failed = runtime.records().expect("records");
    let failed = failed.iter().find(|row| row.id == id).expect("failed");
    assert_eq!(failed.state, JobState::Failed);
    assert!(!failed.progress.contains("abcdefgh"));
}

#[test]
fn separate_resource_pools_keep_io_responsive_and_preserve_partial_cancellation() {
    let runtime = Runtime::new();
    let render = runtime
        .submit("render", Resource::Render, |context| {
            while !context.cancel.is_cancelled() {
                thread::sleep(Duration::from_millis(5));
            }
            Err(RuntimeError::Cancelled {
                partial: Some(serde_json::json!({"outputs":["already-finished.mp4"]})),
            })
        })
        .expect("submit render");
    let io = runtime
        .submit("io", Resource::General, |context| {
            context.report("final progress");
            Ok(serde_json::json!(42))
        })
        .expect("submit io");
    let start = Instant::now();
    let mut completed_io = false;
    let mut flushed = false;
    while start.elapsed() < Duration::from_secs(2) && !completed_io {
        for event in runtime.drain_events() {
            match event {
                JobEvent::Progress { id, message } if id == io => {
                    flushed |= message == "final progress"
                }
                JobEvent::Completed { record, result } if record.id == io => {
                    assert_eq!(result.expect("io result"), 42);
                    completed_io = true;
                }
                _ => {}
            }
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert!(completed_io && flushed);
    runtime.cancel(&render);
    while runtime.active() && start.elapsed() < Duration::from_secs(2) {
        thread::sleep(Duration::from_millis(5));
    }
    let record = runtime
        .records()
        .expect("records")
        .into_iter()
        .find(|row| row.id == render)
        .expect("render retained");
    assert_eq!(record.state, JobState::Cancelled);
    assert_eq!(
        record.partial_result.expect("partial result")["outputs"][0],
        "already-finished.mp4"
    );
}

#[cfg(unix)]
#[test]
fn cancellation_reaps_owned_tree_and_bounded_output_never_deadlocks() {
    let mut command = ProcessSpec::new("sh");
    command.args = [
        "-c",
        "head -c 100000 /dev/zero; head -c 100000 /dev/zero >&2",
    ]
    .map(Into::into)
    .to_vec();
    command.max_capture = 4096;
    let output = run_process(&command, &CancelToken::new(), None).expect("large output");
    assert_eq!(output.status, 0);
    assert!(output.truncated);
    assert_eq!(output.stdout.len(), 4096);
    assert_eq!(output.stderr.len(), 4096);
    command.args = ["-c", "sleep 60 & wait"].map(Into::into).to_vec();
    let cancel = CancelToken::new();
    let stop = cancel.clone();
    let worker = thread::spawn(move || run_process(&command, &stop, None));
    thread::sleep(Duration::from_millis(100));
    let started = Instant::now();
    cancel.cancel();
    assert!(matches!(
        worker.join().expect("join"),
        Err(RuntimeError::Cancelled { .. })
    ));
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[cfg(unix)]
#[test]
fn output_is_incremental_preserves_line_breaks_and_decodes_split_utf8() {
    let mut spec = ProcessSpec::new("sh");
    spec.args=["-c","printf partial; sleep 0.35; printf '\\n'; printf '\\344'; sleep 0.12; printf '\\270'; sleep 0.12; printf '\\255'; printf '\\nend\\n'"].map(Into::into).to_vec();
    let start = Instant::now();
    let mut first = None;
    let mut streamed = String::new();
    let output = run_process(
        &spec,
        &CancelToken::new(),
        Some(&mut |text| {
            if first.is_none() {
                first = Some(start.elapsed());
            }
            streamed.push_str(text);
        }),
    )
    .expect("incremental output");
    assert!(first.expect("first update") < Duration::from_millis(300));
    assert_eq!(streamed, "partial\n中\nend\n");
    assert_eq!(streamed.as_bytes(), output.stdout);
}

#[cfg(unix)]
#[test]
fn callback_failure_still_terminates_and_reaps_the_child() {
    let folder = tempfile::tempdir().expect("temp");
    let file = folder.path().join("child.pid");
    let mut spec = ProcessSpec::new("sh");
    spec.args = vec![
        "-c".into(),
        "echo $$ > \"$1\"; printf update; sleep 60".into(),
        "owned-test".into(),
        file.clone().into_os_string(),
    ];
    let result = std::panic::catch_unwind(|| {
        let _ = run_process(
            &spec,
            &CancelToken::new(),
            Some(&mut |_| panic!("simulated callback failure")),
        );
    });
    assert!(result.is_err());
    let pid = std::fs::read_to_string(file)
        .expect("pid")
        .trim()
        .parse::<i32>()
        .expect("pid integer");
    assert!(
        nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_err(),
        "child must be reaped"
    );
}
