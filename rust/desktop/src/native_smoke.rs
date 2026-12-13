//! Synthetic native-window capture driver. This proves view rendering and
//! embedded media plumbing only; it never calls live integrations or speakers.
use crate::{DesktopApp, model::PAGES};
use eframe::egui;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub struct NativeSmoke {
    pub directory: PathBuf,
    pub index: usize,
    pub ready: bool,
    pub failed: Option<String>,
    pub result: Arc<Mutex<Option<bool>>>,
    stage: u8,
    due: Instant,
    start: Instant,
}
impl NativeSmoke {
    pub const TOTAL: usize = 9 * 2 * 3;
    pub fn new(directory: PathBuf, result: Arc<Mutex<Option<bool>>>) -> Self {
        Self {
            directory,
            index: 0,
            ready: false,
            failed: None,
            result,
            stage: 0,
            due: Instant::now(),
            start: Instant::now(),
        }
    }
    pub fn filename(&self, index: usize) -> PathBuf {
        let page = index % 9;
        let size = (index / 9) % 3;
        let theme = if index / 27 == 0 { "dark" } else { "light" };
        self.directory.join(format!(
            "page-{page}-{}-{theme}-{}.png",
            PAGES[page].replace([' ', '·'], "-"),
            ["1080x700", "1280x720", "1450x900"][size]
        ))
    }
    pub fn captured(&mut self) {
        self.index += 1;
        self.stage = 0;
        self.due = Instant::now();
    }
    pub fn ready_to_capture(&self) -> bool {
        self.ready && self.stage == 2
    }
    pub fn take_capture(&mut self) {
        self.stage = 3;
    }
    pub fn tick(app: &mut DesktopApp, ctx: &egui::Context) {
        let Some(mut smoke) = app.native_smoke.take() else {
            return;
        };
        if smoke.start.elapsed() > Duration::from_secs(600) {
            smoke.failed = Some("Native UI capture timed out".into());
        }
        if smoke.failed.is_some() || smoke.index == Self::TOTAL {
            let success = smoke.failed.is_none();
            if let Ok(mut result) = smoke.result.lock() {
                *result = Some(success);
            }
            println!(
                "Rust native desktop capture success={success} captures={}/{} pixels_per_point={:.3} null_audio=true output={} failure={}",
                smoke.index,
                Self::TOTAL,
                ctx.pixels_per_point(),
                smoke.directory.display(),
                smoke.failed.as_deref().unwrap_or("")
            );
            app.playback.close();
            app.close_ready = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if smoke.ready && Instant::now() >= smoke.due {
            match smoke.stage {
                0 => {
                    let size = (smoke.index / 9) % 3;
                    let (width, height) = [(1080.0, 700.0), (1280.0, 720.0), (1450.0, 900.0)][size];
                    app.ui.page = smoke.index % 9;
                    app.ui
                        .forms
                        .flags
                        .insert("appearance.light".into(), smoke.index / 27 > 0);
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                        width, height,
                    )));
                    if app.ui.page == 2 {
                        app.playback.seek(0.2);
                        app.playback.play(true);
                    }
                    smoke.stage = 1;
                    smoke.due = Instant::now() + Duration::from_millis(350);
                }
                1 => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(
                        smoke.index,
                    )));
                    smoke.stage = 2;
                }
                _ => {}
            }
        }
        app.native_smoke = Some(smoke);
    }
}
