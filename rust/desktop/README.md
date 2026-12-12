# Native desktop

`douyin_desktop` provides the Rust eframe/egui application through `run()`, the silent headless `smoke_test()`, and `native_smoke_test()` (an actual native window, synthetic local data and explicit null audio).

The nine pages contain working controllers: source research and license grants; authorized downloads and engine diagnostics; independent clip editing, embedded playback and exports; ASR, SRT quality checks, translation and narration; affiliate products and CSV reports; schema-driven Postiz scheduling and receipt reconciliation; preferences, OS credentials and privacy/log tools; durable batch jobs; and delivery preflight. Native dialogs run on workers. SQL, file hashing, model work, HTTP and media processes run outside the UI thread through `douyin_runtime`.

The Studio retains the four original output formats, crop/pad modes, color adjustments, trim IN/OUT, rectangle masks and OCR, CTA styles, subtitle/narration assets, source credits, per-clip state, .dhproject.json projects, original/rendered previews and individual/batch export. A dedicated playback actor owns the audio device and decoding processes. Opening a new source closes the previous source before a cancellable probe; closing, switching and application teardown cancel an active probe. The full application passes the same shared geometry normalization used by renders into the player.

Publication freezes file identity, destinations, provider settings, caption, server and credential before the review dialog. The dialog shows the actual destination/settings payload. Only explicit confirmation submits it; durable receipts prevent duplicate retry after uncertain outcomes. A second scheduling flow waits until the active preparation/submission completes.

## Building

Development without inference libraries:

```sh
cargo test --manifest-path rust/desktop/Cargo.toml
cargo clippy --manifest-path rust/desktop/Cargo.toml --all-targets -- -D warnings
cargo run --manifest-path rust/desktop/Cargo.toml --example desktop
```

A distributable application must enable `native-models`; a default development build reports the missing capability instead of substituting Python inference. Use the application packaging entrypoint and pinned native dependency instructions in [../media/WINDOWS_BUNDLE.md](../media/WINDOWS_BUNDLE.md) and [../packaging/README.md](../packaging/README.md). The production build includes native OCR/ASR, FFmpeg/FFprobe, the required native libraries, model assets, engine executables and licenses. F2 and yt-dlp remain explicitly approved external engines. No QML or Python application UI is loaded.

On Linux, eframe needs X11/EGL development headers and a running display for native windows. The audio dependency generates bindings with libclang; CI pins Clang/libclang 19 and its matching resource directory. Windows builds use the x64 MSVC developer environment and LLVM 19.1.7. The portable bundle places its OFL-licensed Noto CJK font under `app/fonts`; installed system fonts retain preference. OS keyring behavior and audible native playback require Windows validation on the actual executable.

## Native capture protocol

```sh
UI_AUDIT_SCREENSHOTS=/absolute/owned/evidence DOUYINHEHE_UI_SCALE=1 \
  cargo run --manifest-path rust/desktop/Cargo.toml --example native-smoke
```

The driver creates its own temporary local media/database inputs, displays 12 clips, renders all nine pages in both themes at three logical window sizes, writes 54 screenshots, and exits unsuccessfully on seed/capture failure. It never calls live publication or translation services. Set `DOUYINHEHE_UI_SCALE` to `1`, `1.25`, or `1.5`; invalid/nonfinite/out-of-range values fail clearly. The reported `pixels_per_point` is egui's logical scale, not a claim of physical OS DPI changes.

Run native playback CI separately via `../desktop-spike/ci/windows-smoke.ps1`. That protocol tests moving embedded frames, pause, seek, resume, source switch and close using an explicit null sink. It does not prove speaker output. Shipping acceptance also requires real Windows audio, source dialogs and drag/drop, task cancellation/process-tree teardown, packaged OCR/ASR and credentials, plus review of page captures at all three scales. See [EVIDENCE.md](EVIDENCE.md) for observed results and remaining gates.

## Opt-in developer benchmark support

The `benchmark-support` feature exposes `benchmark_support::benchmark_project(&Path)` and `benchmark_support::benchmark_receipts(&Path)` for the native developer tools. It is disabled by default. These use the actual 500-clip editor snapshot, normal controller Runtime submission/completion, a real atomic project save and an isolated SQLite receipt page. A headless egui frame loop measures heartbeat gaps while feature-only injected worker delays model 200ms save /150ms query latency. Returned metadata distinguishes these measurements from Qt timers, native display rendering and real disk benchmarks. No network services or user database are used.
