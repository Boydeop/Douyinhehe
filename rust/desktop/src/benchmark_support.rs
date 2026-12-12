//! Opt-in, offline workloads for the native developer benchmarks.
//! Timings come from real EditorModel snapshots, controller submissions,
//! background storage operations and egui Context::run frames. Controlled
//! worker sleeps model slow I/O; they are not measurements of disk speed.
use crate::{DesktopApp, model::Forms, operations};
use anyhow::{Context, Result, ensure};
use douyin_runtime::{CancelToken, JobState, TaskContext};
use douyin_storage::Store;
use eframe::egui;
use serde_json::{Value, json};
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

#[derive(Clone)]
pub(crate) struct Workload {
    store: Store,
    save_delay: Duration,
    query_delay: Duration,
}
impl Workload {
    pub(crate) fn execute(
        &self,
        name: &str,
        forms: &Forms,
        payload: &Value,
        task: &TaskContext,
    ) -> Option<Result<Value>> {
        match name {
            "save_project" => Some((|| {
                controlled_delay(self.save_delay, &task.cancel)?;
                operations::execute(name, forms, payload, task)
            })()),
            "rows" if payload["table"] == "receipts" => {
                Some(self.query(forms, payload, &task.cancel))
            }
            _ => None,
        }
    }
    fn query(&self, forms: &Forms, payload: &Value, cancel: &CancelToken) -> Result<Value> {
        controlled_delay(self.query_delay, cancel)?;
        operations::rows_with_store(&self.store, forms, payload)
    }
}
fn controlled_delay(duration: Duration, cancel: &CancelToken) -> Result<()> {
    let due = Instant::now() + duration;
    while Instant::now() < due {
        cancel.check()?;
        thread::sleep(
            due.saturating_duration_since(Instant::now())
                .min(Duration::from_millis(5)),
        );
    }
    cancel.check()?;
    Ok(())
}
fn app(root: &Path) -> Result<(DesktopApp, egui::Context)> {
    let mut app = DesktopApp::new(true);
    app.initialized = true;
    app.ui.editor.output = root.join("renders").to_string_lossy().into_owned();
    app.logger = crate::logs::LogWriter::new(root.to_owned());
    app.benchmark_workload = Some(Workload {
        store: Store::open(root.join("benchmark.db"))?,
        save_delay: Duration::from_millis(200),
        query_delay: Duration::from_millis(150),
    });
    let ctx = egui::Context::default();
    Ok((app, ctx))
}
#[derive(Default)]
struct Heartbeat {
    ticks: Vec<Instant>,
    frames: usize,
}
impl Heartbeat {
    fn tick(&mut self, app: &mut DesktopApp, ctx: &egui::Context) -> Result<()> {
        self.ticks.push(Instant::now());
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1080.0, 700.0),
                )),
                ..Default::default()
            },
            |ctx| app.ui(ctx),
        );
        ensure!(
            !output.shapes.is_empty(),
            "benchmark controller frame rendered no content"
        );
        self.frames += 1;
        Ok(())
    }
    fn run_for(
        &mut self,
        app: &mut DesktopApp,
        ctx: &egui::Context,
        duration: Duration,
    ) -> Result<()> {
        let end = Instant::now() + duration;
        while Instant::now() < end {
            let start = Instant::now();
            self.tick(app, ctx)?;
            thread::sleep(Duration::from_millis(10).saturating_sub(start.elapsed()));
        }
        Ok(())
    }
    fn finish_jobs(&mut self, app: &mut DesktopApp, ctx: &egui::Context) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.runtime.active() || !app.pending.is_empty() {
            ensure!(
                Instant::now() < deadline,
                "benchmark controller completion timed out"
            );
            self.run_for(app, ctx, Duration::from_millis(10))?;
        }
        if let Some(error) = &app.ui.alert {
            anyhow::bail!("benchmark controller: {error}");
        }
        for record in app.runtime.records()? {
            ensure!(
                record.state == JobState::Succeeded,
                "benchmark task {} ended {:?}",
                record.title,
                record.state
            );
        }
        app.logger.flush()?;
        Ok(())
    }
    fn gap(&self) -> Result<f64> {
        self.ticks
            .windows(2)
            .map(|pair| pair[1].duration_since(pair[0]).as_secs_f64())
            .reduce(f64::max)
            .context("not enough actual egui heartbeat frames")
    }
}
fn method() -> Value {
    json!({
        "ui":"headless egui Context::run using the real DesktopApp controller and its Runtime",
        "heartbeat_interval_ms":10,
        "timing":"Instant wall clock; frames include controller polling and page rendering; OS scheduling is not controlled",
        "controlled_save_delay_ms":200,
        "controlled_receipt_query_delay_ms":150,
        "audio":"explicit null mode; no source opened",
        "external_services":false,
        "physical_native_window":false,
        "qt_timer_equivalence":false
    })
}

/// Five actual 500-clip EditorModel snapshots, followed by the normal
/// save-project controller path while the headless egui loop keeps rendering.
pub fn benchmark_project(root: &Path) -> Result<Value> {
    std::fs::create_dir_all(root)?;
    let scratch = tempfile::Builder::new()
        .prefix("desktop-project-bench-")
        .tempdir_in(root)?
        .keep();
    let (mut app, ctx) = app(scratch.as_path())?;
    let paths = (0..500)
        .map(|i| scratch.as_path().join(format!("clip-{i}.mp4")))
        .collect::<Vec<_>>();
    app.ui.editor.import(&paths);
    ensure!(
        app.ui.editor.clips.len() == 500,
        "benchmark requires 500 real clip states"
    );
    let mut samples = Vec::new();
    let mut snapshot = Value::Null;
    for _ in 0..5 {
        let start = Instant::now();
        snapshot = std::hint::black_box(app.ui.editor.payload());
        samples.push(start.elapsed().as_secs_f64());
    }
    let mut sorted = samples.clone();
    sorted.sort_by(f64::total_cmp);
    let json_bytes = serde_json::to_vec(&snapshot)?.len();
    app.ui.editor.project_path = Some(scratch.as_path().join("project.json"));
    let mut heartbeat = Heartbeat::default();
    heartbeat.run_for(&mut app, &ctx, Duration::from_millis(40))?;
    let start = Instant::now();
    app.save_project(None);
    let submit_seconds = start.elapsed().as_secs_f64();
    ensure!(
        app.save_active,
        "normal project save did not submit a worker"
    );
    heartbeat.finish_jobs(&mut app, &ctx)?;
    heartbeat.run_for(&mut app, &ctx, Duration::from_millis(40))?;
    let saved: Value =
        serde_json::from_slice(&std::fs::read(scratch.as_path().join("project.json"))?)?;
    ensure!(
        saved["clips"] == snapshot["clips"],
        "saved project differs from measured snapshot"
    );
    let mut measurement = method();
    measurement["project_artifact"] = json!(scratch.join("project.json"));
    measurement["scratch_workdir"] = json!(scratch);
    Ok(json!({
        "project_snapshot_500":{"seconds":samples,"median":sorted[2],"json_bytes":json_bytes,"clips":500,"serialization":"compact serde_json UTF-8, measured after snapshot timing"},
        "slow_project_async":{"submit_seconds":submit_seconds,"timer_ticks":heartbeat.ticks.len(),"max_tick_gap_seconds":heartbeat.gap()?,"egui_frames":heartbeat.frames},
        "method":measurement
    }))
}

/// A deliberately blocking receipt-query control and the actual asynchronous
/// receipt page controller, both querying the same isolated 51-row Store.
pub fn benchmark_receipts(root: &Path) -> Result<Value> {
    std::fs::create_dir_all(root)?;
    let scratch = tempfile::Builder::new()
        .prefix("desktop-receipts-bench-")
        .tempdir_in(root)?
        .keep();
    let (mut app, ctx) = app(scratch.as_path())?;
    app.ui.page = 5;
    let workload = app
        .benchmark_workload
        .clone()
        .context("missing benchmark workload")?;
    for i in 0..51 {
        workload.store.begin_submission(
            &format!("offline-benchmark-{i}"),
            &json!({"synthetic":true,"index":i}),
        )?;
    }
    let payload = json!({"table":"receipts","page":0,"counts":true});
    let mut result = serde_json::Map::new();
    for mode in ["sync", "async"] {
        let mut heartbeat = Heartbeat::default();
        heartbeat.run_for(&mut app, &ctx, Duration::from_millis(50))?;
        let start = Instant::now();
        if mode == "sync" {
            let response = workload.query(&app.ui.forms, &payload, &CancelToken::new())?;
            ensure!(
                response["next"] == true
                    && response["rows"].as_array().is_some_and(|r| r.len() == 50),
                "seeded receipt query did not fetch 51 and page 50 rows"
            );
        } else {
            app.rows("receipts", 0, true);
        }
        let submit_seconds = start.elapsed().as_secs_f64();
        heartbeat.finish_jobs(&mut app, &ctx)?;
        heartbeat.run_for(&mut app, &ctx, Duration::from_millis(50))?;
        if mode == "async" {
            let table = app
                .ui
                .tables
                .get("receipts")
                .context("receipt completion absent")?;
            ensure!(
                !table.loading && table.rows.len() == 50 && table.has_next,
                "receipt controller failed to apply actual paginated results"
            );
        }
        result.insert(format!("receipts_{mode}"),json!({"submit_seconds":submit_seconds,"max_tick_gap_seconds":heartbeat.gap()?,"ticks":heartbeat.ticks.len(),"egui_frames":heartbeat.frames}));
    }
    result.insert("method".into(), method());
    Ok(Value::Object(result))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_benchmarks_execute_the_snapshot_save_and_receipt_controllers() -> Result<()> {
        let root = tempfile::tempdir()?;
        let project = benchmark_project(root.path())?;
        ensure!(
            project["project_snapshot_500"]["seconds"]
                .as_array()
                .is_some_and(|v| v.len() == 5),
            "five snapshot samples missing"
        );
        ensure!(
            project["project_snapshot_500"]["json_bytes"]
                .as_u64()
                .is_some_and(|v| v > 500),
            "snapshot serialization absent"
        );
        let receipts = benchmark_receipts(root.path())?;
        for value in [
            &project["slow_project_async"],
            &receipts["receipts_sync"],
            &receipts["receipts_async"],
        ] {
            ensure!(
                value["submit_seconds"]
                    .as_f64()
                    .is_some_and(|v| v.is_finite() && v >= 0.0),
                "missing real submission duration"
            );
            ensure!(
                value["max_tick_gap_seconds"]
                    .as_f64()
                    .is_some_and(|v| v.is_finite() && v > 0.0),
                "missing heartbeat measurements"
            );
        }
        println!("{}", json!({"project":project,"receipts":receipts}));
        Ok(())
    }
}
