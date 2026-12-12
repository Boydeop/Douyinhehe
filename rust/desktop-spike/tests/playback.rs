use anyhow::{Result, bail};
use douyinhehe_desktop_spike::player::{AudioMode, HEIGHT, Player, WIDTH};
use douyinhehe_desktop_spike::view::SpikeApp;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

// Hold native Windows process handles before teardown, so PID reuse cannot
// produce a false cleanup verdict. Linux verifies disappearance from /proc.
struct ChildWitness {
    ids: Vec<u32>,
    #[cfg(target_os = "windows")]
    handles: Vec<windows_sys::Win32::Foundation::HANDLE>,
}
impl ChildWitness {
    fn capture(ids: Vec<u32>) -> Result<Self> {
        anyhow::ensure!(!ids.is_empty(), "no decoder processes to observe");
        let witness = Self {
            ids,
            #[cfg(target_os = "windows")]
            handles: Vec::new(),
        };
        #[cfg(target_os = "windows")]
        let mut witness = witness;
        #[cfg(target_os = "windows")]
        for id in &witness.ids {
            // SAFETY: requesting SYNCHRONIZE for an existing owned child PID;
            // successful handles remain owned by this witness until Drop.
            let handle = unsafe {
                windows_sys::Win32::System::Threading::OpenProcess(
                    windows_sys::Win32::System::Threading::PROCESS_SYNCHRONIZE,
                    0,
                    *id,
                )
            };
            anyhow::ensure!(
                !handle.is_null(),
                "OpenProcess({id}): {}",
                std::io::Error::last_os_error()
            );
            witness.handles.push(handle);
        }
        Ok(witness)
    }
    fn assert_reaped(&self) -> Result<()> {
        anyhow::ensure!(!self.ids.is_empty(), "missing child witnesses");
        #[cfg(target_os = "linux")]
        for id in &self.ids {
            anyhow::ensure!(
                !Path::new(&format!("/proc/{id}")).exists(),
                "decoder {id} was not reaped"
            );
        }
        #[cfg(target_os = "windows")]
        for (id, handle) in self.ids.iter().zip(&self.handles) {
            // SAFETY: the witness retains a valid SYNCHRONIZE process handle.
            let state =
                unsafe { windows_sys::Win32::System::Threading::WaitForSingleObject(*handle, 0) };
            anyhow::ensure!(
                state == windows_sys::Win32::Foundation::WAIT_OBJECT_0,
                "decoder {id} is not terminated (wait result {state})"
            );
        }
        Ok(())
    }
}
#[cfg(target_os = "windows")]
impl Drop for ChildWitness {
    fn drop(&mut self) {
        for handle in &self.handles {
            // SAFETY: these handles were opened by capture and closed once.
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(*handle);
            }
        }
    }
}

fn fixture(path: &Path, audio_duration: f64, video_duration: f64, frequency: usize) -> Result<()> {
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
        .arg(format!(
            "testsrc2=size=320x180:rate=30:duration={video_duration}"
        ))
        .args(["-f", "lavfi", "-i"])
        .arg(format!(
            "sine=frequency={frequency}:sample_rate=48000:duration={audio_duration}"
        ))
        .args(["-c:v", "mpeg4", "-threads", "1", "-q:v", "4", "-c:a", "aac"])
        .arg(path)
        .status()?;
    if !status.success() {
        bail!("Fixture FFmpeg failed: {status}");
    }
    Ok(())
}

fn until(
    player: &mut Player,
    timeout: Duration,
    predicate: impl Fn(&Player) -> bool,
) -> Result<()> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        player.tick();
        if let Some(error) = &player.last_error {
            bail!("Player error: {error}");
        }
        if predicate(player) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(5));
    }
    bail!(
        "Timed out at {:.3}s / {} frames",
        player.position,
        player.frames_presented
    )
}

fn hash(frame: &[u8]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    frame.hash(&mut hasher);
    hasher.finish()
}

#[test]
fn real_ffmpeg_moving_video_audio_pause_seek_switch_and_cancel() -> Result<()> {
    let root = tempfile::tempdir()?;
    let first = root.path().join("Vietnamese clip đậm dấu.mp4");
    let second = root.path().join("second clip.mp4");
    fixture(&first, 4.0, 4.0, 440)?;
    fixture(&second, 3.0, 3.0, 880)?;
    let mut player = Player::new("ffmpeg".into(), "ffprobe".into(), AudioMode::Null);
    player.open(&first)?;
    assert!((player.info.as_ref().expect("probed media").duration - 4.0).abs() < 0.1);
    until(&mut player, Duration::from_secs(3), |p| p.frame.is_some())?;
    assert_eq!(
        player.frame.as_ref().expect("first frame").rgb.len(),
        WIDTH * HEIGHT * 3
    );
    assert_eq!(player.position, 0.0);
    assert_eq!(player.audio_counters(), (0, 0));
    let initial_hash = hash(&player.frame.as_ref().expect("first frame").rgb);
    let mut hashes = HashSet::from([initial_hash]);
    player.set_playing(true);
    let start = Instant::now();
    while player.position < 0.6 && start.elapsed() < Duration::from_secs(3) {
        player.tick();
        if let Some(frame) = &player.frame {
            hashes.insert(hash(&frame.rgb));
        }
        thread::sleep(Duration::from_millis(5));
    }
    assert!(player.position >= 0.6, "audio master clock advanced");
    assert!(hashes.len() >= 8, "actual moving frames, not one image");
    let frame = player.frame.as_ref().expect("playing frame");
    assert!(
        (player.position - frame.pts).abs() < 0.10,
        "video follows consumed PCM clock"
    );
    let (samples, nonzero) = player.audio_counters();
    assert!(
        samples > 48_000 && nonzero > 10_000,
        "decoded nonzero stereo audio reached the callback"
    );
    player.set_playing(false);
    player.tick();
    let paused = player.position;
    thread::sleep(Duration::from_millis(200));
    player.tick();
    assert!(
        (player.position - paused).abs() < 0.02,
        "pause freezes media clock"
    );
    player.seek(1.7)?;
    until(&mut player, Duration::from_secs(3), |p| p.frame.is_some())?;
    assert!((player.frame.as_ref().expect("seek frame").pts - 1.7).abs() < 0.002);
    assert!(!player.playing);
    assert_eq!(
        player.audio_counters(),
        (0, 0),
        "paused seek does not play audio"
    );
    player.set_playing(true);
    until(&mut player, Duration::from_secs(3), |p| p.position > 1.9)?;
    player.seek(0.4)?;
    assert!(player.playing, "playing seek retains playback state");
    until(&mut player, Duration::from_secs(3), |p| {
        p.position > 0.6 && p.frame.is_some()
    })?;
    let old_ids = player.child_ids();
    let witness = ChildWitness::capture(old_ids.clone())?;
    let start = Instant::now();
    player.open(&second)?;
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(player.position, 0.0);
    assert!(!player.playing);
    assert_eq!(player.info.as_ref().expect("second source").path, second);
    assert!(player.child_ids().iter().all(|id| !old_ids.contains(id)));
    witness.assert_reaped()?;
    player.set_playing(true);
    until(&mut player, Duration::from_secs(3), |p| p.position > 0.15)?;
    let witness = ChildWitness::capture(player.child_ids())?;
    let start = Instant::now();
    player.close();
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(player.child_ids().is_empty());
    assert!(player.info.is_none() && player.frame.is_none());
    witness.assert_reaped()?;
    Ok(())
}

#[test]
fn short_audio_tail_does_not_stall_longer_video_and_egui_embeds_texture() -> Result<()> {
    let root = tempfile::tempdir()?;
    let file = root.path().join("short audio.mp4");
    fixture(&file, 0.3, 1.1, 440)?;
    let mut player = Player::new("ffmpeg".into(), "ffprobe".into(), AudioMode::Null);
    player.open(&file)?;
    player.set_playing(true);
    until(&mut player, Duration::from_secs(4), |p| p.position >= 1.0)?;
    until(&mut player, Duration::from_secs(2), |p| !p.playing)?;
    assert!(player.frames_presented >= 25);
    player.close();
    let mut app = SpikeApp::new(
        vec![file],
        "ffmpeg".into(),
        "ffprobe".into(),
        AudioMode::Null,
        false,
    );
    let context = eframe::egui::Context::default();
    let start = Instant::now();
    let mut texture_uploaded = false;
    while start.elapsed() < Duration::from_secs(3) {
        let output = context.run(Default::default(), |ctx| app.ui(ctx));
        texture_uploaded |= output
            .textures_delta
            .set
            .iter()
            .any(|(_, image)| image.image.size() == [WIDTH, HEIGHT]);
        if texture_uploaded {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(
        texture_uploaded,
        "actual decoded RGB image uploaded as embedded egui texture"
    );
    assert!(app.player.frame.is_some());
    Ok(())
}
