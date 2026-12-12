# Local CTranslate2 integration review

No service calls, model download or weights are used. `abi_review.py` uses the actual prepared Linux shim and standard ctypes for local function signatures, buffer copies and error ownership. Run from the repository root:

```
.venv/bin/python rust/research/native-contract-probes/ct2-engine/abi_review.py /workspace/scratch/ct2-native-prepared-v2 2
```

The original ABI 1 output remains in `abi-review.json`; ABI 2 rerun is `abi-review-v2.json`. The script checks the current source/shim hashes against the selected prepared artifact, so do not reuse an old artifact after changing its source.

`vocabulary_review.py` calls the actual native SDK inspection API and an independent C++ driver linked directly to the exact same official 4.9.1 SDK. Its 15 cases compare the direct SDK with the C ABI output; three also exercise the safe Rust client with a bare relative bridge override. `vocabulary-review.json` retains all outcomes. Build only the tiny review drivers, reusing the existing target directory:

```
mkdir -p /tmp/asr-vocabulary-review
g++ -std=c++17 -O0 -Irust/ct2-engine/vendor/ctranslate2-4.9.1/include rust/research/native-contract-probes/ct2-engine/vocabulary-sdk-driver.cpp -L/workspace/scratch/ct2-native-prepared-v2 -Wl,-rpath,/workspace/scratch/ct2-native-prepared-v2 -l:libctranslate2-5cf58fc0.so.4.9.1 -o /tmp/asr-vocabulary-review/ct2-vocabulary-sdk
CARGO_HOME=/workspace/scratch/cargo RUSTUP_HOME=/workspace/scratch/rustup CARGO_TARGET_DIR=/workspace/scratch/rust-target /workspace/scratch/cargo/bin/cargo build --offline --manifest-path rust/research/native-contract-probes/Cargo.toml --bin ct2-client-review
.venv/bin/python rust/research/native-contract-probes/ct2-engine/vocabulary_review.py
```

Paths describe the reviewed Cloud environment. No model inference or actual Windows execution is claimed by these fixtures.
