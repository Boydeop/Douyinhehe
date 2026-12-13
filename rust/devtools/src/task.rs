use crate::{Scratch, measure_memory, round_seconds, seconds};
use anyhow::{Result, bail, ensure};
use clap::Parser;
use douyin_integrations::{CancelToken, PostizClient, postiz::clear_schema_cache};
use douyin_runtime::{JobEvent, ProcessSpec, Resource, Runtime, run_process};
use serde_json::{Value, json};
use std::{
    io::Write,
    path::Path,
    process::Command,
    sync::{Arc, atomic::Ordering},
    thread,
    time::{Duration, Instant},
};

#[derive(Parser)]
struct Arguments {
    #[arg(long)]
    output_dir: Option<std::path::PathBuf>,
    #[arg(long, hide = true)]
    emit_output: bool,
    #[arg(long, hide = true)]
    fixture_check: Option<i32>,
}

pub fn emit_output() -> Result<()> {
    let mut stdout = std::io::stdout().lock();
    let mut stderr = std::io::stderr().lock();
    for _ in 0..1024 {
        stdout.write_all(&[b'x'; 8192])?;
        stderr.write_all(&[b'y'; 8192])?;
    }
    Ok(())
}

pub fn process_workload(executable: &Path, repeats: usize) -> Result<Value> {
    let mut results = json!({});
    for name in ["communicate", "bounded"] {
        let mut samples = Vec::new();
        for _ in 0..repeats {
            let ((stdout, stderr), peak, elapsed) = measure_memory(|| {
                if name == "communicate" {
                    let output = Command::new(executable).arg("--emit-output").output()?;
                    ensure!(output.status.success(), "Output fixture child failed");
                    Ok((output.stdout, output.stderr))
                } else {
                    let mut spec = ProcessSpec::new(executable);
                    spec.args.push("--emit-output".into());
                    spec.timeout = Duration::from_secs(10);
                    let output = run_process(&spec, &CancelToken::new(), None)?;
                    ensure!(
                        output.status == 0 && output.truncated,
                        "Bounded fixture did not finish with truncated capture"
                    );
                    Ok((output.stdout, output.stderr))
                }
            })?;
            let returned = stdout.len() + stderr.len();
            ensure!(
                returned
                    == if name == "communicate" {
                        16 * 1024 * 1024
                    } else {
                        2 * 1024 * 1024
                    },
                "Unexpected captured output length"
            );
            samples.push(json!({"seconds":round_seconds(elapsed,4),"peak_bytes":peak,"returned_bytes":returned}));
            std::hint::black_box((stdout, stderr));
        }
        results[name] = json!(samples);
    }
    Ok(results)
}

pub fn progress_burst() -> Result<Value> {
    let runtime = Runtime::new();
    let start = Instant::now();
    let id = runtime.submit("Synthetic progress burst", Resource::General, |task| {
        for index in 0..10_000 {
            task.report(index.to_string());
        }
        Ok(Value::Null)
    })?;
    let mut signals = 0;
    let mut last = String::new();
    let mut complete = false;
    while !complete {
        for event in runtime.drain_events() {
            match event {
                JobEvent::Progress {
                    id: event_id,
                    message,
                } if event_id == id => {
                    signals += 1;
                    last = message;
                }
                JobEvent::Completed { record, result } if record.id == id => {
                    result.map_err(|error| anyhow::anyhow!(error))?;
                    complete = true;
                }
                _ => (),
            }
        }
        if start.elapsed() > Duration::from_secs(10) {
            bail!("Progress burst timed out");
        }
        if !complete {
            thread::sleep(Duration::from_millis(1));
        }
    }
    ensure!(
        last == "9999" && signals > 0 && signals <= 10_000,
        "Progress coalescing lost the final report"
    );
    Ok(json!({"reports":10000,"signals":signals,"seconds":seconds(start,6),"last":last}))
}

pub fn schema_cache() -> Result<Value> {
    clear_schema_cache();
    let transport = Arc::new(crate::overlay::SchemaTransport::new(Duration::from_millis(
        2,
    )));
    let client = PostizClient::with_transport(
        "synthetic-schema-benchmark",
        "https://benchmark.invalid",
        transport.clone(),
    )?;
    let mut results = json!({});
    for phase in ["cold", "warm", "force"] {
        let before = transport.calls.load(Ordering::Relaxed);
        let start = Instant::now();
        for index in 0..20 {
            std::hint::black_box(client.integration_settings(
                &index.to_string(),
                phase == "force",
                &CancelToken::new(),
            )?);
        }
        let calls = transport.calls.load(Ordering::Relaxed) - before;
        ensure!(
            calls == if phase == "warm" { 0 } else { 20 },
            "Schema cache did not perform its intended workload"
        );
        results[format!("schema_{phase}")] = json!({"rpc_count":calls,"seconds":seconds(start,6)});
    }
    clear_schema_cache();
    Ok(results)
}

pub fn run(output: Option<&Path>, executable: &Path) -> Result<()> {
    let scratch = Scratch::create(output, "task")?;
    let mut results = process_workload(executable, 3)?;
    results["progress_burst"] = progress_burst()?;
    results
        .as_object_mut()
        .unwrap()
        .extend(schema_cache()?.as_object().unwrap().clone());
    let mut project = douyin_desktop::benchmark_support::benchmark_project(&scratch.work)?;
    let mut method = project
        .as_object_mut()
        .unwrap()
        .remove("method")
        .ok_or_else(|| anyhow::anyhow!("Native editor benchmark omitted method metadata"))?;
    let snapshot = project["project_snapshot_500"].as_object_mut().unwrap();
    method["snapshot_clips"] = snapshot
        .remove("clips")
        .ok_or_else(|| anyhow::anyhow!("Native editor benchmark omitted clip count"))?;
    method["snapshot_serialization"] = snapshot
        .remove("serialization")
        .ok_or_else(|| anyhow::anyhow!("Native editor benchmark omitted serialization method"))?;
    method["save_egui_frames"] = project["slow_project_async"]
        .as_object_mut()
        .unwrap()
        .remove("egui_frames")
        .ok_or_else(|| anyhow::anyhow!("Native editor benchmark omitted frame count"))?;
    results
        .as_object_mut()
        .unwrap()
        .extend(project.as_object().unwrap().clone());
    scratch.finish(results,json!({"process":"native fixture emits 8 MiB each stdout/stderr; std Command full capture versus actual native run_process 1 MiB per-stream bound", "progress":"10000 reports through real native Runtime worker and coalesced JobEvent channel", "schemas":"actual native schema cache with 20 channels and 2 ms offline transport", "project":method}))?;
    Ok(())
}

pub fn entry() -> Result<()> {
    let args = Arguments::parse();
    if args.emit_output {
        return emit_output();
    }
    if let Some(code) = args.fixture_check {
        println!("stdout100%");
        eprint!("stderr\r\n");
        std::process::exit(code);
    }
    run(args.output_dir.as_deref(), &std::env::current_exe()?)
}
