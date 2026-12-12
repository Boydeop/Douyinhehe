use crate::player::{AudioMode, HEIGHT, Player, WIDTH};
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct SpikeApp {
    pub player: Player,
    paths: Vec<PathBuf>,
    selected: usize,
    texture: Option<TextureHandle>,
    error: Option<String>,
    seek: f64,
    seek_dragging: bool,
    audio_mode: AudioMode,
    smoke_start: Option<Instant>,
    smoke_phase: usize,
    observed_frame_hashes: std::collections::HashSet<u64>,
    pub smoke_result: Arc<Mutex<Option<bool>>>,
    captured: usize,
    required_captures: usize,
}

impl SpikeApp {
    pub fn new(
        paths: Vec<PathBuf>,
        ffmpeg: PathBuf,
        ffprobe: PathBuf,
        mode: AudioMode,
        smoke: bool,
    ) -> Self {
        let required_captures = if std::env::var_os("SPIKE_SCREENSHOT_DIR").is_some() {
            paths.len().min(2)
        } else {
            0
        };
        let mut app = Self {
            player: Player::new(ffmpeg, ffprobe, mode),
            paths,
            selected: 0,
            texture: None,
            error: None,
            seek: 0.0,
            seek_dragging: false,
            audio_mode: mode,
            smoke_start: smoke.then(Instant::now),
            smoke_phase: 0,
            observed_frame_hashes: Default::default(),
            smoke_result: Arc::new(Mutex::new(None)),
            captured: 0,
            required_captures,
        };
        app.open_selected();
        app
    }

    fn open_selected(&mut self) {
        self.texture = None;
        self.error = self.paths.get(self.selected).and_then(|path| {
            self.player
                .open(path)
                .err()
                .map(|error| format!("{error:#}"))
        });
        self.seek = 0.0;
        self.seek_dragging = false;
    }

    pub fn ui(&mut self, context: &egui::Context) {
        if let Some(folder) = std::env::var_os("SPIKE_SCREENSHOT_DIR") {
            for event in context.input(|input| input.events.clone()) {
                if let egui::Event::Screenshot { image, .. } = event {
                    let folder = PathBuf::from(&folder);
                    let result = std::fs::create_dir_all(&folder).and_then(|()| {
                        let path = folder.join(format!("embedded-{}.png", self.captured));
                        let bytes: Vec<u8> = image
                            .pixels
                            .iter()
                            .flat_map(|pixel| pixel.to_array())
                            .collect();
                        image::save_buffer(
                            path,
                            &bytes,
                            image.width() as u32,
                            image.height() as u32,
                            image::ColorType::Rgba8,
                        )
                        .map_err(std::io::Error::other)
                    });
                    if let Err(error) = &result {
                        self.error = Some(format!("Screenshot failed: {error}"));
                    }
                    if result.is_ok() {
                        self.captured += 1;
                    }
                }
            }
        }
        if self.player.tick()
            && let Some(frame) = self.player.frame.as_ref()
        {
            let image = ColorImage::from_rgb([WIDTH, HEIGHT], &frame.rgb);
            if let Some(texture) = self.texture.as_mut() {
                texture.set(image, TextureOptions::LINEAR);
            } else {
                self.texture =
                    Some(context.load_texture("embedded-video", image, TextureOptions::LINEAR));
            }
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            frame.rgb.hash(&mut hasher);
            self.observed_frame_hashes.insert(hasher.finish());
        }
        egui::TopBottomPanel::top("status").show(context, |ui| {
            ui.heading("Douyinhehe · Rust embedded playback spike");
            ui.label("Actual decoded video textures and callback-driven stereo audio; not an external player.");
            if self.audio_mode == AudioMode::Null {
                ui.colored_label(egui::Color32::YELLOW, "TEST MODE: null audio output. No claim of audible hardware acceptance.");
            }
        });
        egui::SidePanel::left("clips").show(context, |ui| {
            ui.label("Clips");
            let mut selection = None;
            for (index, path) in self.paths.iter().enumerate() {
                if ui
                    .selectable_label(
                        self.selected == index,
                        path.file_name().unwrap_or_default().to_string_lossy(),
                    )
                    .clicked()
                {
                    selection = Some(index);
                }
            }
            if let Some(index) = selection {
                self.selected = index;
                self.open_selected();
            }
        });
        egui::CentralPanel::default().show(context, |ui| {
            if let Some(texture) = &self.texture {
                // The video is a texture inside this egui surface. FFmpeg never
                // creates a second video window or displays the source itself.
                ui.add(egui::Image::new(texture).max_width(ui.available_width()));
            } else {
                ui.label("Waiting for decoded video frame…");
            }
            let duration = self.player.info.as_ref().map_or(0.0, |info| info.duration);
            ui.horizontal(|ui| {
                if ui.button(if self.player.playing { "Pause" } else { "Play" }).clicked() {
                    self.player.set_playing(!self.player.playing);
                }
                if ui.button("Restart").clicked() {
                    self.error = self.player.seek(0.0).err().map(|error| format!("{error:#}"));
                }
                if ui.button("Close / cancel decoders").clicked() {
                    self.player.close();
                    self.texture = None;
                }
                ui.label(format!("{:.3} / {:.3} s", self.player.position, duration));
            });
            if !self.seek_dragging {
                self.seek = self.player.position;
            }
            let slider = ui.add(egui::Slider::new(&mut self.seek, 0.0..=duration).text("Seek seconds"));
            if slider.drag_started() { self.seek_dragging = true; }
            if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                self.seek_dragging = false;
                self.error = self.player.seek(self.seek).err().map(|error| format!("{error:#}"));
            }
            let (samples, nonzero) = self.player.audio_counters();
            ui.label(format!("Presented: {} frames; consumed: {samples} PCM samples ({nonzero} nonzero); children: {:?}", self.player.frames_presented, self.player.child_ids()));
            if let Some(error) = self.error.as_ref().or(self.player.last_error.as_ref()) {
                ui.colored_label(egui::Color32::RED, error);
            }
        });
        self.drive_smoke(context);
        context.request_repaint_after(Duration::from_millis(10));
    }

    fn drive_smoke(&mut self, context: &egui::Context) {
        let Some(start) = self.smoke_start else {
            return;
        };
        let elapsed = start.elapsed().as_secs_f64();
        let result = match self.smoke_phase {
            0 if elapsed > 0.3 => {
                self.player.set_playing(true);
                self.smoke_phase = 1;
                Ok(())
            }
            1 if self.player.position > 0.6 => {
                context.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                self.player.set_playing(false);
                self.smoke_phase = 2;
                Ok(())
            }
            2 if elapsed > 1.5 => {
                self.smoke_phase = 3;
                self.player.seek(1.5)
            }
            3 if elapsed > 2.0 => {
                self.player.set_playing(true);
                self.smoke_phase = 4;
                Ok(())
            }
            4 if elapsed > 2.8 && self.paths.len() > 1 => {
                self.selected = 1;
                self.open_selected();
                self.player.set_playing(true);
                self.smoke_phase = 5;
                Ok(())
            }
            5 if self.player.position > 0.35 && self.player.frame.is_some() => {
                context.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                self.smoke_phase = 6;
                Ok(())
            }
            _ => Ok(()),
        };
        if let Err(error) = result {
            self.error = Some(format!("{error:#}"));
        }
        if let Some(captures_ready) =
            capture_completion(elapsed, self.captured, self.required_captures)
        {
            if !captures_ready && self.error.is_none() {
                self.error = Some(format!(
                    "Screenshot delivery deadline exceeded: saved {}/{} required captures after {elapsed:.3}s",
                    self.captured, self.required_captures
                ));
            }
            let (samples, nonzero) = self.player.audio_counters();
            let success = self.error.is_none()
                && self.player.last_error.is_none()
                && self.observed_frame_hashes.len() > 10
                && samples > 1000
                && nonzero > 100;
            let success =
                success && captures_ready && (self.paths.len() < 2 || self.smoke_phase == 6);
            if let Ok(mut result) = self.smoke_result.lock() {
                *result = Some(success);
            }
            println!(
                "desktop-ui-smoke success={success} unique_decoded_frames={} audio_samples={samples} nonzero={nonzero} phase={} pixels_per_point={:.3} captures={}/{} elapsed={elapsed:.3}",
                self.observed_frame_hashes.len(),
                self.smoke_phase,
                context.pixels_per_point(),
                self.captured,
                self.required_captures
            );
            if !success {
                let detail = self
                    .error
                    .as_ref()
                    .or(self.player.last_error.as_ref())
                    .map_or(
                        "No decoder error; inspect phase/frame/audio counters above.",
                        String::as_str,
                    );
                eprintln!(
                    "Native playback smoke failure: {}",
                    detail.chars().take(2000).collect::<String>()
                );
            }
            self.player.close();
            self.smoke_start = None;
            context.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for SpikeApp {
    fn update(&mut self, context: &egui::Context, _frame: &mut eframe::Frame) {
        self.ui(context);
    }
}

// Native screenshots are returned on a later repaint. Four seconds is the
// original playback observation minimum, not a screenshot-delivery deadline.
fn capture_completion(elapsed: f64, captured: usize, required: usize) -> Option<bool> {
    let ready = captured >= required;
    if elapsed > 4.0 && (ready || elapsed >= 20.0) {
        Some(ready)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::capture_completion;
    #[test]
    fn delayed_second_capture_must_arrive_before_successful_completion() {
        assert_eq!(
            capture_completion(3.9, 2, 2),
            None,
            "retain playback observation minimum"
        );
        assert_eq!(
            capture_completion(4.1, 1, 2),
            None,
            "one async capture cannot close the window"
        );
        assert_eq!(
            capture_completion(7.5, 2, 2),
            Some(true),
            "finish once the delayed capture is saved"
        );
        assert_eq!(capture_completion(19.9, 1, 2), None);
        assert_eq!(
            capture_completion(20.0, 1, 2),
            Some(false),
            "missing capture must fail at the bounded deadline"
        );
        assert_eq!(
            capture_completion(4.1, 0, 0),
            Some(true),
            "non-capture smoke retains its original criteria"
        );
    }
}
