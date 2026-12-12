//! Offline application-owned developer workloads, using the native application APIs.
#![forbid(unsafe_code)]

pub mod check;
pub mod history;
pub mod overlay;
pub mod task;

use anyhow::{Context, Result};
use clap::Parser;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Parser)]
pub struct BenchmarkArgs {
    /// Directory for results.json and an isolated, retained synthetic workload.
    #[arg(long)]
    pub output_dir: Option<PathBuf>,
}

/// Every invocation has its own work directory. Existing databases or downloads
/// in the selected output directory are never opened or cleared.
pub struct Scratch {
    pub root: PathBuf,
    pub work: PathBuf,
}
impl Scratch {
    pub fn create(output: Option<&Path>, name: &str) -> Result<Self> {
        let root = if let Some(output) = output {
            fs::create_dir_all(output)?;
            fs::canonicalize(output)?
        } else {
            tempfile::Builder::new()
                .prefix(&format!("douyin-{name}-bench-"))
                .tempdir()?
                .keep()
        };
        let work = tempfile::Builder::new()
            .prefix(&format!("{name}-work-"))
            .tempdir_in(&root)?
            .keep();
        Ok(Self { root, work })
    }
    pub fn finish(&self, mut results: Value, methods: Value) -> Result<PathBuf> {
        round_ui_timings(&mut results)?;
        results["_measurement"] = json!({
            "engine": "native Rust",
            "platform": {"os":std::env::consts::OS,"arch":std::env::consts::ARCH,"build":if cfg!(debug_assertions) {"debug"} else {"release"}},
            "timing": "monotonic wall clock; rounded seconds; not a Python/Qt speed-equivalence assertion",
            "memory": "peak_bytes is sampled process resident working set in bytes (1 ms polling plus endpoints), not Python tracemalloc allocations; child memory excluded",
            "scratch_workdir": self.work,
            "methods": methods,
        });
        let encoded = serde_json::to_vec_pretty(&results)?;
        // Replace even a pre-existing results.json symlink without following it.
        let mut temporary = tempfile::NamedTempFile::new_in(&self.root)?;
        temporary.write_all(&encoded)?;
        temporary.as_file().sync_all()?;
        let target = self.root.join("results.json");
        temporary.persist(&target).map_err(|error| error.error)?;
        println!("{}", String::from_utf8(encoded)?);
        println!("Results: {}", target.display());
        Ok(target)
    }
}

// Desktop instrumentation retains full precision internally; the original
// helpers publish these timing fields at six decimal places.
fn round_ui_timings(value: &mut Value) -> Result<()> {
    match value {
        Value::Object(fields) => {
            for (key, value) in fields {
                if [
                    "seconds",
                    "median",
                    "submit_seconds",
                    "max_tick_gap_seconds",
                ]
                .contains(&key.as_str())
                {
                    if let Value::Array(samples) = value {
                        for sample in samples {
                            *sample = json!(round_seconds(
                                sample.as_f64().context("Non-numeric timing sample")?,
                                6
                            ));
                        }
                    } else {
                        *value = json!(round_seconds(
                            value.as_f64().context("Non-numeric timing value")?,
                            6
                        ));
                    }
                } else {
                    round_ui_timings(value)?;
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                round_ui_timings(item)?;
            }
        }
        _ => (),
    }
    Ok(())
}

pub fn seconds(start: Instant, digits: i32) -> f64 {
    round_seconds(start.elapsed().as_secs_f64(), digits)
}
pub fn round_seconds(value: f64, digits: i32) -> f64 {
    let factor = 10_f64.powi(digits);
    (value * factor).round_ties_even() / factor
}

fn resident_bytes() -> Result<usize> {
    memory_stats::memory_stats()
        .map(|stats| stats.physical_mem)
        .context("The OS did not supply process resident-memory statistics")
}

/// Run a real workload while sampling its process's working set. The return
/// value remains live for the final sample, so retained query results count.
pub fn measure_memory<T>(work: impl FnOnce() -> Result<T>) -> Result<(T, usize, f64)> {
    let peak = Arc::new(AtomicUsize::new(resident_bytes()?));
    let stop = Arc::new(AtomicBool::new(false));
    let poll_peak = peak.clone();
    let poll_stop = stop.clone();
    let sampler = thread::spawn(move || {
        while !poll_stop.load(Ordering::Acquire) {
            if let Ok(bytes) = resident_bytes() {
                poll_peak.fetch_max(bytes, Ordering::Relaxed);
            }
            thread::sleep(Duration::from_millis(1));
        }
    });
    let start = Instant::now();
    let value = work();
    let elapsed = seconds(start, 6);
    if let Ok(bytes) = resident_bytes() {
        peak.fetch_max(bytes, Ordering::Relaxed);
    }
    stop.store(true, Ordering::Release);
    sampler
        .join()
        .map_err(|_| anyhow::anyhow!("Memory sampler panicked"))?;
    Ok((value?, peak.load(Ordering::Relaxed), elapsed))
}
