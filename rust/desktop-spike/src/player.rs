use anyhow::{Context, Result, anyhow, bail};
use crossbeam_channel::{Receiver, Sender, TryRecvError, bounded};
use miniaudio::{Backend, Context as AudioContext, Device, DeviceConfig, DeviceType, Format};
use serde_json::Value;
use std::collections::VecDeque;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const WIDTH: usize = 640;
pub const HEIGHT: usize = 360;
pub const FPS: f64 = 30.0;
const SAMPLE_RATE: u32 = 48_000;
const CHANNELS: usize = 2;
const MAX_AUDIO_SAMPLES: usize = SAMPLE_RATE as usize; // Half a second, stereo.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AudioMode {
    /// A real device is required. Failure is an error, never silent mute.
    Device,
    /// Explicit test-only clocked sink; does not prove audible hardware output.
    Null,
}

#[derive(Clone, Debug)]
pub struct MediaInfo {
    pub path: PathBuf,
    pub duration: f64,
    pub has_audio: bool,
    pub rotation_ccw: f64,
    /// Verified shared geometry supplied by the full application.
    pub normalization_filter: Option<String>,
}

impl MediaInfo {
    pub fn probe(path: &Path, ffprobe: &Path) -> Result<Self> {
        if !path.is_file() {
            bail!("Video file does not exist: {}", path.display());
        }
        let output = Command::new(ffprobe)
            .args([
                "-v",
                "error",
                "-show_streams",
                "-show_format",
                "-of",
                "json",
            ])
            .arg(path)
            .output()
            .context("Starting FFprobe")?;
        if !output.status.success() {
            bail!(
                "FFprobe failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        let meta: Value = serde_json::from_slice(&output.stdout)?;
        Self::from_metadata(path, &meta)
    }

    pub fn from_metadata(path: &Path, meta: &Value) -> Result<Self> {
        let streams = meta["streams"].as_array().context("Missing streams")?;
        let video = streams
            .iter()
            .find(|stream| stream["codec_type"] == "video")
            .context("No video stream")?;
        let duration = meta["format"]["duration"]
            .as_str()
            .context("Missing duration")?
            .parse::<f64>()?;
        if !duration.is_finite() || duration <= 0.0 {
            bail!("Invalid duration");
        }
        let rotation = video["side_data_list"]
            .as_array()
            .and_then(|rows| rows.iter().find_map(|row| row["rotation"].as_f64()))
            .or_else(|| {
                video["tags"]["rotate"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
            })
            .unwrap_or(0.0);
        if !rotation.is_finite() {
            bail!("Invalid rotation");
        }
        Ok(Self {
            path: path.to_owned(),
            duration,
            has_audio: streams.iter().any(|stream| stream["codec_type"] == "audio"),
            rotation_ccw: rotation.rem_euclid(360.0),
            normalization_filter: None,
        })
    }

    fn filter(&self) -> String {
        let rotation = match self.rotation_ccw {
            0.0 => String::new(),
            90.0 => ",transpose=cclock".into(),
            180.0 => ",hflip,vflip".into(),
            270.0 => ",transpose=clock".into(),
            value => {
                format!(",rotate=-{value}*PI/180:ow=rotw(-{value}*PI/180):oh=roth(-{value}*PI/180)")
            }
        };
        let normalization = self
            .normalization_filter
            .clone()
            .unwrap_or_else(|| format!("scale=iw*sar:ih,setsar=1{rotation}"));
        format!(
            "{normalization},scale={WIDTH}:{HEIGHT}:force_original_aspect_ratio=decrease,pad={WIDTH}:{HEIGHT}:(ow-iw)/2:(oh-ih)/2,fps={FPS}"
        )
    }
}

#[derive(Clone, Debug)]
pub struct VideoFrame {
    pub pts: f64,
    pub rgb: Vec<u8>,
}

#[derive(Default)]
struct AudioBuffer {
    samples: VecDeque<f32>,
    consumed_samples: u64,
    nonzero_samples: u64,
    eof: bool,
}

impl AudioBuffer {
    fn fill(&mut self, output: &mut [f32], playing: bool, volume: f32) {
        output.fill(0.0);
        if !playing {
            return;
        }
        // Always consume complete stereo frames; an underrun emits silence and
        // does not advance media time. Decode queues are bounded separately.
        let available = self.samples.len().min(output.len()) / CHANNELS * CHANNELS;
        for target in &mut output[..available] {
            if let Some(sample) = self.samples.pop_front() {
                *target = sample * volume;
                self.consumed_samples += 1;
                self.nonzero_samples += u64::from(sample != 0.0);
            }
        }
    }

    fn seconds(&self) -> f64 {
        self.consumed_samples as f64 / CHANNELS as f64 / f64::from(SAMPLE_RATE)
    }
}

struct DecodeProcess {
    child: Arc<Mutex<Child>>,
    reader: Option<JoinHandle<()>>,
}

struct Session {
    base: f64,
    cancel: Arc<AtomicBool>,
    playing: Arc<AtomicBool>,
    volume: Arc<AtomicU32>,
    audio: Arc<Mutex<AudioBuffer>>,
    device: Option<Device>,
    has_audio: bool,
    frames: Receiver<Result<VideoFrame, String>>,
    processes: Vec<DecodeProcess>,
    error: Arc<Mutex<Option<String>>>,
    silent_position: f64,
    silent_since: Option<Instant>,
    audio_tail: Option<(f64, Instant)>,
}

impl Session {
    fn start(info: &MediaInfo, ffmpeg: &Path, base: f64, mode: AudioMode) -> Result<Self> {
        let cancel = Arc::new(AtomicBool::new(false));
        let playing = Arc::new(AtomicBool::new(false));
        let audio = Arc::new(Mutex::new(AudioBuffer::default()));
        let error = Arc::new(Mutex::new(None));
        let (sender, frames) = bounded(4);
        let mut session = Self {
            base,
            cancel,
            playing,
            volume: Arc::new(AtomicU32::new(0.6_f32.to_bits())),
            audio,
            device: None,
            has_audio: info.has_audio,
            frames,
            processes: Vec::new(),
            error,
            silent_position: base,
            silent_since: None,
            audio_tail: None,
        };
        if info.has_audio {
            let context = match mode {
                AudioMode::Device => AudioContext::new(real_audio_backends(), None),
                AudioMode::Null => AudioContext::new(&[Backend::Null], None),
            }
            .map_err(|e| anyhow!("Audio backend initialization failed: {e:?}"))?;
            let mut config = DeviceConfig::new(DeviceType::Playback);
            config.playback_mut().set_format(Format::F32);
            config.playback_mut().set_channels(CHANNELS as u32);
            config.set_sample_rate(SAMPLE_RATE);
            config.set_period_size_in_milliseconds(10);
            let audio = session.audio.clone();
            let playing = session.playing.clone();
            let volume = session.volume.clone();
            config.set_data_callback(move |_device, output, _input| {
                let output = output.as_samples_mut::<f32>();
                output.fill(0.0);
                if let Ok(mut buffer) = audio.try_lock() {
                    buffer.fill(
                        output,
                        playing.load(Ordering::Acquire),
                        f32::from_bits(volume.load(Ordering::Acquire)),
                    );
                }
            });
            let device = Device::new(Some(context), &config)
                .map_err(|e| anyhow!("Audio output device failed: {e:?}"))?;
            device
                .start()
                .map_err(|e| anyhow!("Audio start failed: {e:?}"))?;
            session.device = Some(device);
        }
        session.spawn_video(info, ffmpeg, sender)?;
        if info.has_audio {
            session.spawn_audio(info, ffmpeg)?;
        }
        Ok(session)
    }

    fn command(info: &MediaInfo, ffmpeg: &Path, base: f64) -> Command {
        let mut command = Command::new(ffmpeg);
        command
            .args([
                "-hide_banner",
                "-nostdin",
                "-v",
                "error",
                "-threads",
                "1",
                "-filter_threads",
                "1",
                "-ss",
            ])
            .arg(format!("{base:.6}"))
            .arg("-noautorotate")
            .arg("-i")
            .arg(&info.path)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        // This spike owns direct FFmpeg children only, never an external player.
        // Production integration must reuse the app's process-tree adapter.
        command
    }

    fn spawn_video(
        &mut self,
        info: &MediaInfo,
        ffmpeg: &Path,
        sender: Sender<Result<VideoFrame, String>>,
    ) -> Result<()> {
        let mut child = Self::command(info, ffmpeg, self.base)
            .args([
                "-map",
                "0:v:0",
                "-an",
                "-vf",
                &info.filter(),
                "-pix_fmt",
                "rgb24",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .spawn()
            .context("Starting video decoder")?;
        let mut stdout = child.stdout.take().context("Missing decoder stdout")?;
        let child = Arc::new(Mutex::new(child));
        let child_worker = child.clone();
        let cancel = self.cancel.clone();
        let base = self.base;
        let reader = thread::spawn(move || {
            let mut index = 0_u64;
            while !cancel.load(Ordering::Acquire) {
                let mut rgb = vec![0; WIDTH * HEIGHT * 3];
                match stdout.read_exact(&mut rgb) {
                    Ok(()) => {
                        let frame = VideoFrame {
                            pts: base + index as f64 / FPS,
                            rgb,
                        };
                        if !send_frame(&sender, Ok(frame), &cancel) {
                            break;
                        }
                        index += 1;
                    }
                    Err(error) if error.kind() == ErrorKind::UnexpectedEof => break,
                    Err(error) => {
                        send_frame(&sender, Err(format!("Video decode read: {error}")), &cancel);
                        break;
                    }
                }
            }
            if let Ok(mut process) = child_worker.lock() {
                if cancel.load(Ordering::Acquire) {
                    let _ = process.kill();
                }
                if let Ok(status) = process.wait()
                    && !status.success()
                    && !cancel.load(Ordering::Acquire)
                {
                    send_frame(
                        &sender,
                        Err(format!("Video decoder exited: {status}")),
                        &cancel,
                    );
                }
            }
        });
        self.processes.push(DecodeProcess {
            child,
            reader: Some(reader),
        });
        Ok(())
    }

    fn spawn_audio(&mut self, info: &MediaInfo, ffmpeg: &Path) -> Result<()> {
        let mut child = Self::command(info, ffmpeg, self.base)
            .args([
                "-map", "0:a:0", "-vn", "-ac", "2", "-ar", "48000", "-f", "f32le", "pipe:1",
            ])
            .spawn()
            .context("Starting audio decoder")?;
        let mut stdout = child.stdout.take().context("Missing audio stdout")?;
        let child = Arc::new(Mutex::new(child));
        let child_worker = child.clone();
        let cancel = self.cancel.clone();
        let audio = self.audio.clone();
        let error = self.error.clone();
        let reader = thread::spawn(move || {
            let mut chunk = vec![0_u8; 960 * CHANNELS * 4];
            while !cancel.load(Ordering::Acquire) {
                // Read whole samples even when a pipe returns a short chunk.
                let bytes = match stdout.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(bytes) => bytes,
                    Err(cause) => {
                        set_error(&error, format!("Audio decode read: {cause}"));
                        break;
                    }
                };
                let mut raw = chunk[..bytes].to_vec();
                while !raw.len().is_multiple_of(4) {
                    let mut byte = [0_u8; 1];
                    match stdout.read_exact(&mut byte) {
                        Ok(()) => raw.push(byte[0]),
                        Err(cause) => {
                            set_error(&error, format!("Truncated audio sample: {cause}"));
                            break;
                        }
                    }
                }
                let samples: Vec<f32> = raw
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                    .collect();
                loop {
                    if cancel.load(Ordering::Acquire) {
                        break;
                    }
                    if let Ok(mut buffer) = audio.lock()
                        && buffer.samples.len() + samples.len() <= MAX_AUDIO_SAMPLES
                    {
                        buffer.samples.extend(samples);
                        break;
                    }
                    thread::sleep(Duration::from_millis(2));
                }
            }
            if let Ok(mut buffer) = audio.lock() {
                buffer.eof = true;
            }
            if let Ok(mut process) = child_worker.lock() {
                if cancel.load(Ordering::Acquire) {
                    let _ = process.kill();
                }
                if let Ok(status) = process.wait()
                    && !status.success()
                    && !cancel.load(Ordering::Acquire)
                {
                    set_error(&error, format!("Audio decoder exited: {status}"));
                }
            }
        });
        self.processes.push(DecodeProcess {
            child,
            reader: Some(reader),
        });
        Ok(())
    }

    fn position(&mut self) -> f64 {
        if self.has_audio {
            if let Ok(buffer) = self.audio.lock() {
                let position = self.base + buffer.seconds();
                if buffer.eof && buffer.samples.is_empty() {
                    let tail = self.audio_tail.get_or_insert((position, Instant::now()));
                    return tail.0
                        + if self.playing.load(Ordering::Acquire) {
                            tail.1.elapsed().as_secs_f64()
                        } else {
                            0.0
                        };
                }
                return position;
            }
            return self.base;
        }
        self.silent_position
            + self
                .silent_since
                .map_or(0.0, |since| since.elapsed().as_secs_f64())
    }

    fn set_playing(&mut self, playing: bool) {
        let current = self.position();
        if let Some(tail) = self.audio_tail.as_mut() {
            *tail = (current, Instant::now());
        }
        if !self.has_audio {
            self.silent_position = current;
            self.silent_since = playing.then(Instant::now);
        }
        self.playing.store(playing, Ordering::Release);
    }

    fn stop(&mut self) {
        self.cancel.store(true, Ordering::Release);
        self.playing.store(false, Ordering::Release);
        if let Some(device) = self.device.take() {
            let _ = device.stop();
            drop(device);
        }
        for process in &self.processes {
            if let Ok(mut child) = process.child.lock() {
                let _ = child.kill();
            }
        }
        for process in &mut self.processes {
            if let Some(reader) = process.reader.take() {
                let _ = reader.join();
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stop();
    }
}

fn set_error(target: &Mutex<Option<String>>, message: String) {
    if let Ok(mut error) = target.lock() {
        *error = Some(message);
    }
}

fn real_audio_backends() -> &'static [Backend] {
    // Explicit lists exclude the null sink: a missing real device must be
    // reported instead of silently pretending that audible playback works.
    #[cfg(target_os = "windows")]
    {
        &[Backend::Wasapi, Backend::DSound, Backend::WinMM]
    }
    #[cfg(target_os = "macos")]
    {
        &[Backend::CoreAudio]
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        &[Backend::PulseAudio, Backend::Alsa, Backend::Jack]
    }
}

fn send_frame(
    sender: &Sender<Result<VideoFrame, String>>,
    mut value: Result<VideoFrame, String>,
    cancel: &AtomicBool,
) -> bool {
    loop {
        if cancel.load(Ordering::Acquire) {
            return false;
        }
        match sender.send_timeout(value, Duration::from_millis(10)) {
            Ok(()) => return true,
            Err(crossbeam_channel::SendTimeoutError::Timeout(previous)) => value = previous,
            Err(crossbeam_channel::SendTimeoutError::Disconnected(_)) => return false,
        }
    }
}

pub struct Player {
    pub info: Option<MediaInfo>,
    pub frame: Option<VideoFrame>,
    pub playing: bool,
    pub position: f64,
    pub frames_presented: u64,
    pub last_error: Option<String>,
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
    mode: AudioMode,
    session: Option<Session>,
    pending: Option<VideoFrame>,
}

impl Player {
    pub fn new(ffmpeg: PathBuf, ffprobe: PathBuf, mode: AudioMode) -> Self {
        Self {
            info: None,
            frame: None,
            playing: false,
            position: 0.0,
            frames_presented: 0,
            last_error: None,
            ffmpeg,
            ffprobe,
            mode,
            session: None,
            pending: None,
        }
    }

    pub fn open(&mut self, path: &Path) -> Result<()> {
        self.close();
        let info = MediaInfo::probe(path, &self.ffprobe)?;
        self.open_probed(info)
    }

    /// Opens already-probed metadata without blocking on another probe.
    pub fn open_probed(&mut self, info: MediaInfo) -> Result<()> {
        self.close();
        let session = Session::start(&info, &self.ffmpeg, 0.0, self.mode)?;
        self.info = Some(info);
        self.session = Some(session);
        self.last_error = None;
        Ok(())
    }

    pub fn set_playing(&mut self, playing: bool) {
        if let Some(session) = self.session.as_mut() {
            session.set_playing(playing);
            self.playing = playing;
        }
    }

    pub fn seek(&mut self, seconds: f64) -> Result<()> {
        let info = self.info.as_ref().context("No video loaded")?.clone();
        if !seconds.is_finite() {
            bail!("Seek must be finite");
        }
        let target = seconds.clamp(0.0, (info.duration - 1.0 / FPS).max(0.0));
        let playing = self.playing;
        self.session.take();
        self.frame = None;
        self.pending = None;
        self.position = target;
        let mut session = Session::start(&info, &self.ffmpeg, target, self.mode)?;
        session.set_playing(playing);
        self.session = Some(session);
        Ok(())
    }

    pub fn tick(&mut self) -> bool {
        let Some(session) = self.session.as_mut() else {
            return false;
        };
        let duration = self.info.as_ref().map_or(0.0, |info| info.duration);
        self.position = session.position().min(duration);
        let mut changed = false;
        loop {
            if self.pending.is_none() {
                match session.frames.try_recv() {
                    Ok(Ok(frame)) => self.pending = Some(frame),
                    Ok(Err(error)) => {
                        self.last_error = Some(error);
                        break;
                    }
                    Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
                }
            }
            if self
                .pending
                .as_ref()
                .is_some_and(|frame| frame.pts <= self.position + 0.002)
            {
                self.frame = self.pending.take();
                self.frames_presented += 1;
                changed = true;
            } else {
                break;
            }
        }
        if let Ok(mut error) = session.error.lock()
            && let Some(error) = error.take()
        {
            self.last_error = Some(error);
        }
        if self.playing && self.position >= duration {
            session.set_playing(false);
            self.playing = false;
        }
        changed
    }

    pub fn audio_counters(&self) -> (u64, u64) {
        self.session
            .as_ref()
            .and_then(|session| {
                session
                    .audio
                    .lock()
                    .ok()
                    .map(|buffer| (buffer.consumed_samples, buffer.nonzero_samples))
            })
            .unwrap_or((0, 0))
    }

    pub fn set_volume(&self, volume: f32) {
        if volume.is_finite()
            && let Some(session) = &self.session
        {
            session
                .volume
                .store(volume.clamp(0.0, 1.0).to_bits(), Ordering::Release);
        }
    }

    pub fn child_ids(&self) -> Vec<u32> {
        self.session
            .as_ref()
            .map(|session| {
                session
                    .processes
                    .iter()
                    .filter_map(|process| process.child.lock().ok().map(|child| child.id()))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn close(&mut self) {
        self.session.take();
        self.pending = None;
        self.frame = None;
        self.info = None;
        self.playing = false;
        self.position = 0.0;
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paused_audio_preserves_queue_and_clock() {
        let mut buffer = AudioBuffer {
            samples: VecDeque::from(vec![0.2; 8]),
            ..Default::default()
        };
        let mut output = [1.0; 8];
        buffer.fill(&mut output, false, 0.6);
        assert_eq!(output, [0.0; 8]);
        assert_eq!(buffer.samples.len(), 8);
        assert_eq!(buffer.seconds(), 0.0);
        buffer.fill(&mut output, true, 0.6);
        assert_eq!(buffer.consumed_samples, 8);
        assert_eq!(buffer.nonzero_samples, 8);
        assert_eq!(buffer.samples.len(), 0);
        assert!((buffer.seconds() - 4.0 / 48_000.0).abs() < 1e-12);
    }

    #[test]
    fn underrun_outputs_silence_without_advancing_clock() {
        let mut buffer = AudioBuffer::default();
        let mut output = [1.0; 16];
        buffer.fill(&mut output, true, 0.6);
        assert_eq!(output, [0.0; 16]);
        assert_eq!(buffer.consumed_samples, 0);
    }

    #[test]
    fn real_audio_mode_cannot_silently_choose_null_backend() {
        assert!(!real_audio_backends().contains(&Backend::Null));
    }
}
