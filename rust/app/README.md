# Native application entry

`cargo run --manifest-path rust/app/Cargo.toml --features native-models --` launches the native egui desktop. The product feature enables both native OCR and native ASR throughout desktop/media; release packaging must include it and the separately licensed model/runtime/engine assets. `cargo run` without `native-models` is a development build; OCR self-test fails explicitly in that build.

The entry retains version `3.8.1rc1`, argparse-compatible CLI help/flag priority, dependency/Store checks, a real masked FFmpeg render and trimmed preview check, native OCR inference, the desktop controller smoke test and downloader/model diagnostics. The generated migration dispatch keeps its original-mode kill switch until full-app lift. CLI replay proves its four recorded CLI cases; it does not establish desktop/model/Windows parity or close the original obligation registry.

Default launch calls `douyin_desktop::run()` and does not invoke original Python application modules. `--ui-smoke-test` calls the native desktop's smoke test; setting `UI_AUDIT_SCREENSHOTS` to an output folder selects its actual window/screenshot audit; its acceptance scope is documented with that crate. `--doctor` reports the native bundled downloader accurately; the original Python package origin is no longer applicable to a separately packaged standalone engine.
