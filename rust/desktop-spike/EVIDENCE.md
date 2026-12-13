# Measured spike evidence

2026-12-10, selected Cloud Debian 13 machine, Rust/Cargo 1.100.1, eframe 0.33.3, om-fork-miniaudio 0.12.2, installed FFmpeg/FFprobe. Sources and exact usage are in [README.md](README.md).

- `cargo check`: passed.
- `cargo fmt --check`: passed after formatting.
- `cargo clippy --all-targets -- -D warnings`: passed.
- `cargo test -- --test-threads=1`: **3 unit tests and 2 real FFmpeg integration tests passed**, none skipped. Integration tests completed in approximately four seconds.
- Tests decoded actual moving video and nonzero stereo PCM; checked frame-to-audio-clock distance, pause, paused/playing seek, source replacement, reaped child processes and bounded close, a short audio track followed by a longer video tail, and actual decoded-image upload to an egui texture.
- Native application built and ran in an actual X11 window on a private Xvfb display, using Mesa software OpenGL and the explicitly selected null audio device. Native renderer screenshots were returned through egui's Screenshot event.
- Final native smoke exited **0** and reported: `desktop-ui-smoke success=true unique_decoded_frames=47 audio_samples=96960 nonzero=96064 phase=6`.

![Decoded video inside the native egui window](evidence/embedded-0.png)

![Decoded video after source switching](evidence/embedded-1.png)

**Not established:** audible hardware output, physical sound/video latency, Windows compilation/runtime/driver behavior or full-editor feature parity. The null device exercises callback timing and PCM consumption, not a speaker. These remain explicit acceptance gates; the spike cannot be described as Windows-accepted or as a completed Rust rewrite.
