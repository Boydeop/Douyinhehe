# Native media acceptance checkpoint

This crate implements application media orchestration in Rust. FFmpeg/FFprobe and
the explicitly approved standalone downloader engines remain external providers.
There is no Python application runtime fallback in this crate. Model-free default
builds are development builds; the product enables both `native-ocr` and
`native-asr` through the app's `native-models` feature.

## Verified evidence

- **244 immutable original cases:** geometry, square-pixel/rotation filters,
  FreeType text bounds, full CTA layout, source metadata and FFmpeg arguments.
  `tests/recorded_behavior.rs` compares exact JSON, including errors. The historic
  Linux font is distributed solely as a licensed test fixture so this recording
  remains portable; app font selection follows its existing platform policy.
- **Real FFmpeg:** integration tests exercise anamorphic rotated input, normalized
  exports/previews, actual black-mask pixels, Unicode SRT, narration audio,
  preflight, atomic non-overwrite/source protection and cancellation.
- **Native OCR:** ten immutable authored frames pass exact raw boxes, text,
  confidence and proposed masks with the original three SHA-pinned ONNX models.
  Repeated inference and a second engine instance pass. OpenCV **5.1.0 + IPP
  2026.1.0** is required: a prior OpenCV4.10 test exposed three confidence changes
  from different perspective crop pixels, which were fixed by matching the engine,
  without changing cases or adding tolerances. The read-only CI helper repeats the
  original twice, checks stability and compares original/recorded/native results.
- **Downloader boundary:** an actual Rust fixture executable exercises fresh F2
  sessions, unsupported-only fallback, access-denied rejection, bounded manifests,
  path confinement, exact URL authorization and cancellation. These are offline
  boundary tests, not a live Douyin access guarantee.
- **Windows SAPI:** native COM APIs type-check for the MSVC target. Real Vietnamese
  voice synthesis and clean-machine Windows runtime acceptance are still required.

## Reproduce

In the selected Cloud workspace, source `ci/native-cloud-env.sh`. Elsewhere build
the pinned engine using `ci/build-opencv.sh` and set its include/link/runtime paths.
Set `DOUYINHEHE_TEST_OCR_MODELS` to the exact three-model folder and
`ORT_DYLIB_PATH` to ONNX Runtime1.32.0. Then run:

```sh
cargo test --locked --manifest-path rust/media/Cargo.toml \
  --features native-ocr,native-asr,test-fixtures
cargo clippy --locked --manifest-path rust/media/Cargo.toml \
  --features native-ocr,native-asr,test-fixtures --all-targets -- -D warnings
python rust/media/ci/verify-ocr.py \
  --binary rust/media/target/debug/media_oracle --report /tmp/ocr-comparison.json
```

The standalone OCR CI workflow captures exact comparison reports plus versions,
model/runtime/binary/corpus hashes and the source-built OpenCV information.
The `rust/media-contract-rs` migration adapter delegates eight operations to this
production crate; its 261 cases include auto-generated error boundaries. Its
`rust-anything` gate must pass with exact messages, key order and zero accepted
or dropped differences. No compiled bridge is a product dependency.

## Open acceptance

See `ASR_STATUS.md` for native CTranslate2/VAD/model-manager details and the current
actual Whisper/SRT corpus result. Native CPU inference compilation alone does not
prove recognition parity. CUDA is a distinct build and needs its own runtime and
corpus acceptance. Linux OCR equality does not establish Windows OCR equality.
`WINDOWS_BUNDLE.md` describes the full CPU DLL/model layout, clean-runner checks
and third-party notice inventory. Whole-application acceptance, GUI wiring,
external-service availability and release/merge approval belong to the coordinator.
