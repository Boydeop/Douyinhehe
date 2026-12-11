# Embedded desktop playback spike

This standalone Cargo workspace tests whether egui can host the existing editor's **moving video and audio**, rather than replacing playback with still frames or an external-player window. It does not implement the nine-page editor and is not a completed migration unit.

## Implementation

- Rust controls two direct FFmpeg subprocesses: bounded RGB video frames (640×360, 30 fps) and 48 kHz float stereo PCM. egui displays decoded pixels in a texture **inside its own window**. No `ffplay`, browser or external media-player window is used.
- `om-fork-miniaudio` drives a native audio callback, at volume 0.6. Consumed PCM samples supply the media clock; video follows that clock. Buffer underrun emits silence without advancing media time. A silent-video/short-audio tail uses a pause-aware monotonic clock.
- Play/pause, forward/backward seek, duration, source switching, decoder cancellation and close are implemented. Seeking restarts bounded decoders and preserves paused/playing state. Drop stops the audio device, kills and reaps FFmpeg children, and joins readers.
- Normal device mode explicitly lists real audio backends and excludes `Null`. An unavailable output device is an error. `--audio-null` is an explicit, visibly marked **test sink**: it invokes the same PCM callback and clock but does not prove audible hardware output.
- Linux uses eframe's Glow/X11 backend; Windows selects wgpu to avoid assuming a modern OpenGL driver exists on a Windows runner. Actual Windows backend behavior remains an acceptance gate.
- An isolated `egui::Context` test checks that a real decoded frame becomes an egui texture. `--ui-smoke` opens a real native window, automatically plays, pauses, seeks, resumes, switches clips and closes; it exits with an error if its moving-frame/audio checks fail. `SPIKE_SCREENSHOT_DIR` saves two native-renderer screenshots.

## Reproduce

Requires Rust, C compiler, FFmpeg/FFprobe and bindgen/libclang. On Linux, miniaudio loads its available audio backend at runtime; this spike did not require ALSA development headers. The original `miniaudio` 0.10 dependency failed on the Cloud host's modern glibc with bindgen 0.54, so the spike uses the `om-fork-miniaudio` 0.12.2 fork, whose sys crate uses bindgen 0.71. Both are upstream crates, not locally patched code.

```sh
cargo fmt --manifest-path rust/desktop-spike/Cargo.toml --check
cargo clippy --manifest-path rust/desktop-spike/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path rust/desktop-spike/Cargo.toml -- --test-threads=1
cargo run --manifest-path rust/desktop-spike/Cargo.toml -- clip-a.mp4 clip-b.mp4
```

`FFMPEG` and `FFPROBE` can point at bundled executables for the native application; the integration fixture generator currently expects `ffmpeg` on PATH. No user files are overwritten by the tests: fixtures live in temporary directories.

On this Cloud host only, clang's resource headers are not installed beside `libclang-19`. A workspace-local build succeeds with:

```sh
export CARGO_HOME=/workspace/scratch/cargo
export RUSTUP_HOME=/workspace/scratch/rustup
export PATH=/workspace/scratch/cargo/bin:$PATH
export CARGO_TARGET_DIR=/workspace/scratch/desktop-spike-target
export BINDGEN_EXTRA_CLANG_ARGS="-isystem $(cc -print-file-name=include)"
```

For a headless native Linux window, the research session extracted Debian's `xvfb` package under `/workspace/scratch/desktop-xvfb` without modifying the system, started a private Xvfb display `:99`, and used `DISPLAY=:99 LIBGL_ALWAYS_SOFTWARE=1`. This proves native X11/egui rendering with Mesa software graphics, not hardware GPU or Windows acceptance.

## Windows CI and acceptance

`ci/windows-smoke.ps1` is a reproducible Windows build/fixture/native-UI smoke script. The parent CI should call it on `windows-latest` after installing Rust, FFmpeg and LLVM/Clang, with an MSVC developer environment available. It must upload the log and PNG directory even when the script fails. A proposed job sequence is:

1. Checkout, set up stable Rust, enter MSVC developer environment, install the same FFmpeg version as the existing portable build, locate LLVM/libclang.
2. Run formatting, clippy with warnings denied and tests with `--test-threads=1`.
3. Run this script's native smoke under wgpu at DPI 100%, 125%, 150%. Capture screenshot artifacts; do not label a null-sink run audible-audio acceptance.
4. Test a real Windows audio endpoint separately: play a known flash/beep fixture, verify sound plus synchronization; pause/resume repeatedly, seek in both directions, switch sources quickly, close while decoding, inspect for surviving FFmpeg children. If hosted CI has no sound endpoint, that item remains pending for interactive acceptance; it must not silently switch to the null sink.
5. Repeat using portable bundled FFmpeg/FFprobe and no installed Python/development checkout. Verify paths containing Vietnamese/Chinese characters and spaces.

The script does not publish or modify the application CI. It is under this spike's path claim only. Windows compilation/runtime success must be reported from a Windows run, never inferred from Linux tests.

## Acceptance evidence and known limits

`EVIDENCE.md` records actual commands/results. Local tests exercise nonzero decoded PCM, changing frame hashes, pause clock, paused/playing seek, source switch/reaped children, bounded close, short-audio tail and real texture upload. They do not measure an external speaker's sound, device latency or physical A/V synchronization.

This is intentionally a spike and is **not ready to wire into the full editor** without further work:

- Probe/seek/source-open currently block the caller during short subprocess startup/teardown. Production must move those operations behind the application's worker/result-generation adapter and preserve edit-during-save/close semantics.
- It normalizes preview display geometry locally; integration must consume the shared verified geometry module instead, and add full existing SAR/rotation test cases. Fixed 30 fps texture timestamps are not preservation of original variable-rate frame PTS.
- Device latency, underrun recovery, audio-device loss/change, malformed media metadata, very large inputs, decoder timeout and diagnostics need production tests. The current FFmpeg stderr is suppressed and generic exit errors are insufficient for final diagnostics.
- Only direct FFmpeg children are spawned. Production must reuse the application's process-tree adapter and redaction policy rather than substituting this limited implementation.
- No native file dialogs, drag/drop, mask editor, source/preview switching state machine, installed font fallback, keyboard accessibility or nine-page GUI is claimed here. These remain in the desktop wave.
- No `rust-anything gate` or obligations claim is made for this isolated feasibility crate. It is build/test evidence for the toolkit choice, not proof that the whole app is ported.

## Primary sources

- [egui/eframe source and platform/features](https://github.com/emilk/egui), [eframe Cargo manifest](https://github.com/emilk/egui/blob/main/crates/eframe/Cargo.toml).
- [miniaudio Rust fork](https://github.com/andreasOM/miniaudio-rs), [miniaudio upstream backend/device documentation](https://miniaud.io/docs/manual/index.html).
- [FFmpeg command-line documentation](https://ffmpeg.org/ffmpeg.html), [filters](https://ffmpeg.org/ffmpeg-filters.html), [FFprobe](https://ffmpeg.org/ffprobe.html).
- [Debian xorg-server packages](https://deb.debian.org/debian/pool/main/x/xorg-server/).
