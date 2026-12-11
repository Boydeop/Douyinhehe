use anyhow::{Result, bail};
use douyinhehe_desktop_spike::player::AudioMode;
use douyinhehe_desktop_spike::view::SpikeApp;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

fn main() -> Result<()> {
    let mut mode = AudioMode::Device;
    let mut smoke = false;
    let mut paths = Vec::new();
    for argument in std::env::args_os().skip(1) {
        if argument == "--audio-null" {
            mode = AudioMode::Null;
        } else if argument == "--ui-smoke" {
            smoke = true;
        } else if argument == "--help" {
            println!(
                "douyinhehe-desktop-spike [--audio-null] [--ui-smoke] VIDEO [VIDEO…]\nFFMPEG and FFPROBE may name the bundled executables. --audio-null is a test sink, not hardware audio acceptance."
            );
            return Ok(());
        } else {
            paths.push(PathBuf::from(argument));
        }
    }
    if paths.is_empty() {
        bail!("Pass at least one video file; use --help for usage.");
    }
    let ffmpeg = std::env::var_os("FFMPEG").map_or_else(|| PathBuf::from("ffmpeg"), PathBuf::from);
    let ffprobe =
        std::env::var_os("FFPROBE").map_or_else(|| PathBuf::from("ffprobe"), PathBuf::from);
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_inner_size([1000.0, 650.0]),
        renderer: renderer(),
        ..Default::default()
    };
    let result = Arc::new(Mutex::new(None));
    let app_result = result.clone();
    let scale = douyinhehe_desktop_spike::configured_scale()?;
    eframe::run_native(
        "Douyinhehe Rust playback spike",
        options,
        Box::new(move |creation| {
            if let Some(scale) = scale {
                creation.egui_ctx.set_zoom_factor(scale);
            }
            let mut app = SpikeApp::new(paths, ffmpeg, ffprobe, mode, smoke);
            app.smoke_result = app_result;
            Ok(Box::new(app))
        }),
    )
    .map_err(|error| anyhow::anyhow!("Native window failed: {error}"))?;
    if smoke
        && result
            .lock()
            .map_err(|_| anyhow::anyhow!("Smoke result lock failed"))?
            .as_ref()
            != Some(&true)
    {
        bail!("Native playback smoke did not pass");
    }
    Ok(())
}

fn renderer() -> eframe::Renderer {
    #[cfg(target_os = "windows")]
    {
        eframe::Renderer::Wgpu
    }
    #[cfg(not(target_os = "windows"))]
    {
        eframe::Renderer::Glow
    }
}
