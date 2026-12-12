# Exact native CTranslate2 bridge

This crate loads the official4.9.1 native engine through a small application-owned
C ABI. The engine and shim own all C++ allocations; caller buffers and numeric
registry handles cross the boundary. Windows compiles the shim `/MD` separately
from the `/MT` Rust/OpenCV product. There are no private-pointer casts, C++ STL
objects crossing CRTs, Python imports or CRT mismatch suppression.

Rust ASR owns model/cache lifecycle, PCM/VAD/features, windows, prompts, fallback,
timestamps, cancellation and SRT output. Generation calls the SDK's **integer**
prompt API directly, preserving duplicate token IDs. The public SDK reader powers
diagnostic vocabulary tests; the removed Rust string adapter is not retained as
test-only implementation. Checked ABI2 POD sizes and typed exception categories
protect the FFI boundary. Relative overrides canonicalize before native loading.

```sh
cargo run --locked --manifest-path rust/ct2-engine/tools/Cargo.toml -- \
  --output /absolute/runtime --cache /absolute/wheel-cache
export DOUYINHEHE_CT2_BRIDGE=/absolute/runtime/libdouyin_ct2_bridge.so
cargo test --locked --manifest-path rust/ct2-engine/Cargo.toml
cargo build --manifest-path rust/media/Cargo.toml --features native-asr --bin asr_oracle
```

On Windows run the same builder inside an x64 MSVC developer shell. It verifies
the official wheel and118 public-header/license hashes, generates the native DLL
import library, invokes explicit `/MD`, verifies MSVCRT directives, and records
imports/source/runtime hashes. No whole upstream engine compilation is needed.

Runtime folder: platform shim, exact engine/OpenMP libraries (plus Windows cuDNN
dispatcher), `ct2-runtime.json`, and `notices/`. Stage only those files; `.lib`,
`.def`, `.obj` and build logs are engineering evidence. Default product discovery
is `<exe_dir>/native/ctranslate2/<shim>`; `DOUYINHEHE_CT2_BRIDGE` supplies an explicit
development/CI override. Windows loads verified absolute paths with
`LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS`, retaining
dependency handles without permanent PATH/search-directory changes.

`asr_oracle --mode runtime` validates hashes/ABI, executes the native seed call and
returns JSON before model/audio/FFmpeg requirements. It loads no Whisper weights.
Copy that executable beside the product when testing default bundle discovery.

Native Linux build,3 ownership/error/ABI tests,8 ASR contracts, actual SDK vocabulary
fixtures, PE export inspection, runtime probe and warnings-denied clippy pass.
Independent ctypes/C++ review additionally passed80 concurrent distinct UTF8 errors
and15 vocabulary fixtures. Windows execution, actual model/SRT equality and CUDA
hardware acceptance remain open. Existing failing model evidence is preserved;
no tolerance, baseline-version change or known-difference waiver is used.
