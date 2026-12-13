# Local ASR math review

Review-only fixtures using the actual pinned NumPy OpenBLAS asset and math library. No models/network or production edits.

From the repository root, run the two Python scripts with `.venv/bin/python`. They use the existing release math oracle and preserve their inputs. The boundary script needs no large allocation: the initial findings were checked capacity overflows. The nonfinite script computes the original frontend fresh and compares every f32 bit.

Build/run the tiny Rust cancellation/concurrency fixture in the existing target directory:

```
CARGO_HOME=/workspace/scratch/cargo RUSTUP_HOME=/workspace/scratch/rustup CARGO_TARGET_DIR=/workspace/scratch/rust-anything-media-target /workspace/scratch/cargo/bin/cargo run --release --offline --manifest-path rust/research/native-contract-probes/asr-math/Cargo.toml
```

`ffi-cancel-concurrency.json` retains actual cancellation propagation, zero-dimension, shape validation, unchanged-input and 160-call/eight-thread results. Paths describe the reviewed Cloud environment. Actual Windows profile/DLL loading remains separate acceptance work.
