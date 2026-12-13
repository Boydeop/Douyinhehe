//! The audio device, probing, decoding, seek and process teardown belong to one
//! dedicated thread. UI actions only send owned commands and read latest state.
use crossbeam_channel::{Sender, unbounded};
use douyinhehe_desktop_spike::player::{AudioMode, MediaInfo, Player, VideoFrame};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
    time::Duration,
};

enum Command {
    Open(PathBuf, u64, douyin_runtime::CancelToken),
    Play(bool),
    Seek(f64),
    Volume(f32),
    Close,
    Shutdown,
}
#[derive(Clone, Default)]
pub struct PlaybackState {
    pub generation: u64,
    pub info: Option<MediaInfo>,
    pub frame: Option<VideoFrame>,
    pub position: f64,
    pub playing: bool,
    pub error: Option<String>,
    pub frame_version: u64,
}
pub struct Playback {
    sender: Sender<Command>,
    state: Arc<Mutex<PlaybackState>>,
    thread: Option<JoinHandle<()>>,
    generation: u64,
    active_probe: Mutex<douyin_runtime::CancelToken>,
}
impl Playback {
    pub fn new(ffmpeg: PathBuf, ffprobe: PathBuf, test_audio: bool) -> Self {
        let (sender, receiver) = unbounded();
        let state = Arc::new(Mutex::new(PlaybackState::default()));
        let output = state.clone();
        let thread = thread::spawn(move || {
            let ffmpeg = if ffmpeg.is_file() {
                ffmpeg
            } else {
                douyin_media::render::find_binary("ffmpeg").unwrap_or(ffmpeg)
            };
            let ffprobe = if ffprobe.is_file() {
                ffprobe
            } else {
                douyin_media::render::find_binary("ffprobe").unwrap_or(ffprobe)
            };
            let mut player = Player::new(
                ffmpeg.clone(),
                ffprobe.clone(),
                if test_audio {
                    AudioMode::Null
                } else {
                    AudioMode::Device
                },
            );
            let mut generation = 0;
            let mut version = 0;
            let mut volume = 0.6;
            loop {
                let mut close = false;
                for command in receiver.try_iter() {
                    let result = match command {
                        Command::Open(path, token, cancel) => {
                            generation = token;
                            player.close();
                            let r = (|| -> anyhow::Result<()> {
                                cancel.check()?;
                                let context = douyin_media::MediaContext {
                                    ffmpeg: ffmpeg.clone(),
                                    ffprobe: ffprobe.clone(),
                                    threads: 1,
                                    cancel: cancel.clone(),
                                };
                                let metadata = douyin_media::probe_video(&context, &path)?;
                                cancel.check()?;
                                let geometry =
                                    douyin_media::VideoGeometry::from_metadata(&metadata)?;
                                let mut info = MediaInfo::from_metadata(&path, &metadata)?;
                                info.normalization_filter = Some(geometry.normalization_filter());
                                player.open_probed(info)
                            })();
                            player.set_volume(volume);
                            r
                        }
                        Command::Play(play) => {
                            player.set_playing(play);
                            Ok(())
                        }
                        Command::Seek(seconds) => {
                            let r = player.seek(seconds);
                            player.set_volume(volume);
                            r
                        }
                        Command::Volume(value) => {
                            volume = value;
                            player.set_volume(value);
                            Ok(())
                        }
                        Command::Close => {
                            player.close();
                            Ok(())
                        }
                        Command::Shutdown => {
                            player.close();
                            close = true;
                            Ok(())
                        }
                    };
                    if let Err(error) = result {
                        player.last_error = Some(error.to_string());
                    }
                }
                if close {
                    break;
                }
                let changed = player.tick();
                if changed {
                    version += 1;
                }
                if let Ok(mut state) = output.lock() {
                    let generation_changed = state.generation != generation;
                    state.generation = generation;
                    state.info = player.info.clone();
                    state.position = player.position;
                    state.playing = player.playing;
                    state.error = player.last_error.clone();
                    if changed || generation_changed {
                        state.frame = player.frame.clone();
                        state.frame_version = version;
                    }
                    if player.info.is_none() {
                        state.frame = None;
                        state.frame_version = version;
                    }
                }
                thread::sleep(Duration::from_millis(5));
            }
        });
        Self {
            sender,
            state,
            thread: Some(thread),
            generation: 0,
            active_probe: Mutex::new(douyin_runtime::CancelToken::new()),
        }
    }
    pub fn open(&mut self, path: PathBuf) -> u64 {
        self.generation += 1;
        let cancel = douyin_runtime::CancelToken::new();
        if let Ok(mut active) = self.active_probe.lock() {
            active.cancel();
            *active = cancel.clone();
        }
        let _ = self
            .sender
            .send(Command::Open(path, self.generation, cancel));
        self.generation
    }
    pub fn play(&self, value: bool) {
        let _ = self.sender.send(Command::Play(value));
    }
    pub fn seek(&self, seconds: f64) {
        let _ = self.sender.send(Command::Seek(seconds));
    }
    pub fn volume(&self, value: f32) {
        let _ = self.sender.send(Command::Volume(value));
    }
    pub fn close(&self) {
        if let Ok(active) = self.active_probe.lock() {
            active.cancel();
        }
        let _ = self.sender.send(Command::Close);
    }
    pub fn snapshot(&self) -> PlaybackState {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }
}
impl Drop for Playback {
    fn drop(&mut self) {
        if let Ok(active) = self.active_probe.lock() {
            active.cancel();
        }
        let _ = self.sender.send(Command::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    #[test]
    fn close_cancels_inflight_probe_without_waiting_for_timeout() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let probe = root.path().join("ffprobe");
        let marker = root.path().join("started");
        std::fs::write(
            &probe,
            format!("#!/bin/sh\ntouch '{}'\nexec sleep 30\n", marker.display()),
        )?;
        std::fs::set_permissions(&probe, std::fs::Permissions::from_mode(0o755))?;
        let source = root.path().join("source.mp4");
        std::fs::write(&source, b"fixture")?;
        let mut playback = Playback::new("ffmpeg".into(), probe, true);
        playback.open(source);
        let start = Instant::now();
        while !marker.exists() && start.elapsed() < Duration::from_secs(3) {
            thread::sleep(Duration::from_millis(10));
        }
        anyhow::ensure!(marker.exists(), "probe did not start");
        let cancelled = Instant::now();
        playback.close();
        drop(playback);
        anyhow::ensure!(
            cancelled.elapsed() < Duration::from_secs(3),
            "close blocked on probe"
        );
        Ok(())
    }
}
