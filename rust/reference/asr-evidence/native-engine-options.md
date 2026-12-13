# Native CTranslate2 engine research — no product cutover

The original baseline remains FasterWhisper1.2.1/CTranslate2 **4.9.1**. This note
does not claim model parity or select a new production backend. The next exact
model comparison must first show actual original/injected encoder-input hashes.

## Actual Windows wheel

Inspected the official PyPI cp312 x64 wheel, without installing or executing it:

- `ctranslate2-4.9.1-cp312-cp312-win_amd64.whl`, 23,105,665 bytes, SHA256
  `627aeb62a3a5a27266f9ebae820189c12eea8db713c8c202ea331c9ec47effcf`.
- It contains a separate **ctranslate2.dll**, 65,495,552 bytes, SHA256
  `00d677b8eec690ee20fb9415c148f97f13398ca80d29a73ee3f18fa7b7bf04e0`.
- PE imports of that DLL are Intel OpenMP, Microsoft C++/UCRT and Windows system
  libraries. It has **no Python DLL dependency**. The separate `_ext.pyd` imports
  both `python312.dll` and `ctranslate2.dll` and need not be shipped by a Rust app.
- The native DLL exports `Whisper::encode`, **both integer and string prompt
  overloads** of `Whisper::generate`, and `set_random_seed`.
- Wheel also includes `libiomp5md.dll` and `cudnn64_9.dll`; it contains no import
  `.lib` and no license/notice file. CPU engine PE imports do not require cuDNN or
  CUDA DLLs. GPU runtime loading/packaging remains a separate acceptance target.

Full component hashes/imports/exports and official wheel URL are recorded in
`windows-native-engine.json`. This is PE inspection, **not Windows execution**.

## Minimal owned bridge

A small CXX crate can compile a wrapper against the exact public CTranslate2
headers and link the official native engine. It need not vendor the56MB raw-sys
crate or rebuild the whole engine. The4.9.1 public include tree plus LICENSE is
118 files/1,510,163 bytes, including the MIT half and nlohmann dependencies.
Pin source commit `88e735ac42a2a97c7c10daec4e7ce9db49edf562` (v4.9.1), retain each
header hash/license, and include this public tree instead of private headers.

The bridge owns a C++ `Whisper` and encoded `StorageView` in opaque classes,
returned through CXX `UniquePtr`. Rust owns the existing VAD/frontend/window/
temperature/prompt/timestamp/cancellation orchestration. Proposed operations:

1. Construct model with the original CPU int8/CUDA float16, replica/thread options.
2. Copy checked `[1, n_mels, frames]` float32 features into an owned StorageView;
   wait on the public `encode(...).get()` before returning an owned encoded view.
3. Pass `rust::Slice<usize>` as `std::vector<std::vector<size_t>>` directly into
   the **public integer generate overload**. Copy IDs, scores and no-speech
   probability back through explicit CXX DTOs. Assign each WhisperOptions field
   by name, preserving the original values and float widths.
4. Expose multilingual/mel metadata and seed through public APIs; convert native
   exceptions to explicit error kinds consistently with the original binding.

No access to `ct2rs_sys` private pointers/layout, transmute, borrowed native model
internals or Python API is needed. CXX's declared native boundary is still an FFI
boundary that must validate sizes/ownership and be tested. Direct integer prompts
also remove the duplicate-token-ID aliasing and duplicate vocabulary-file parsing
found in the current string adapter; they preserve the engine's actual BOM,
platform text mode and unknown-token behavior automatically.

Opaque CXX objects do not automatically become Rust `Send`/`Sync`. Preserve the
current serialized model cache either by constructing/using the engine on a
dedicated owner thread, or by separately auditing any `Send` implementation
against the public replica-pool guarantees and actual destruction/move behavior.
Do not add blanket unsafe thread-safety markers or borrow an internal engine
pointer merely to satisfy the existing global Mutex type.

A scratch C++17 probe, compiled against the pinned4.9.1 public headers, linked the
integer overload and seed symbol from the actual installed4.9.1 ELF engine and
ran successfully. No weights were available for inference. The previous simple
native executable's `ldd` likewise showed no Python runtime. This demonstrates
API/link feasibility only.

## Platform pin/build choices

| Platform | Reuse official native engine | Required acceptance |
|---|---|---|
| Linux x64 | Pin cp312 manylinux_2_27/2_28 wheel SHA256 `18fe1f6a241265b1269ad087f613d7b0fc0d8aac44b3e6eeb36285339918e336`; extract only native engine and its gomp dependency. The CPython wheel tag chooses an artifact; the extracted engine itself has no Python dependency. | Link pinned public headers with compatible libstdc++ ABI; use a stable local SONAME link/rpath, preserve audited native hashes, test clean CPU and requested GPU jobs. Do not claim glibc older than2.27 from this wheel. |
| Windows x64 MSVC | Pin the wheel above; extract engine/OpenMP. Generate `ctranslate2.lib` from actual DLL exports using MSVC `dumpbin`/`lib /def` (including DATA exports), or build the pinned engine to obtain its native import library. | Actual runner must prove import-library generation, CXX link and model inference. Match release STL ABI/iterator level and dynamic MSVC runtime. Package permitted VC runtime/OpenMP dependencies; avoid mixing a `/MT` raw-sys build with the wheel's shared-runtime ABI. No Windows binary was run here. |
| Other architectures/OS | Not inspected in this task. | Select and validate their actual baseline engine/ABI before claiming support; do not use Linux ELF/SVML code as a Windows/Mach-O substitute. |

If wheel engine reuse is unsuitable, build the same4.9.1 source with the official
wheel recipe: MKL2025.3, oneDNN3.1.1, OpenMP and matching CPU-dispatch settings.
That is a larger build and still requires exact model acceptance. Switching the
original to4.9.2 or RUY to make a test pass is not part of either option.

## Licenses and packaging obligations

- CTranslate2 is MIT; retain its upstream LICENSE and copyrights. Public bundled
  half2.2.0 and nlohmann3.11.2 headers also carry MIT notices. A reused CXX wrapper
  or CXX crate requires its selected MIT/Apache notice as applicable.
- Official x86 wheel recipes statically include MKL2025.3 and oneDNN3.1.1.
  oneDNN's Apache2.0 notice/license and the **actual Intel MKL/OpenMP redistribution
  licenses/notices** must be collected from the pinned official packages. The
  wheel's `License: MIT` metadata does not replace third-party runtime notices;
  this research has not obtained a complete shipping notice bundle.
- Linux wheel's GNU OpenMP requires the corresponding GPL/runtime-exception
  notices. Windows requires permitted Microsoft VC runtime distribution notices.
- Do not ship the wheel's unused CUDA/cuDNN pieces in a CPU-only bundle. If GPU
  components are included, pin their actual NVIDIA runtime versions and preserve
  their separate redistribution terms; no GPU packaging acceptance is claimed.

## Primary sources

- PyPI exact artifact metadata: https://pypi.org/pypi/ctranslate2/4.9.1/json
- Exact source: https://github.com/OpenNMT/CTranslate2/tree/88e735ac42a2a97c7c10daec4e7ce9db49edf562
- Public integer API: https://github.com/OpenNMT/CTranslate2/blob/88e735ac42a2a97c7c10daec4e7ce9db49edf562/include/ctranslate2/models/whisper.h
- Official Windows recipe: https://github.com/OpenNMT/CTranslate2/blob/88e735ac42a2a97c7c10daec4e7ce9db49edf562/python/tools/prepare_build_environment_windows.sh
- Official Linux recipe: https://github.com/OpenNMT/CTranslate2/blob/88e735ac42a2a97c7c10daec4e7ce9db49edf562/python/tools/prepare_build_environment_linux.sh
- Export/shared-runtime build rules: https://github.com/OpenNMT/CTranslate2/blob/88e735ac42a2a97c7c10daec4e7ce9db49edf562/CMakeLists.txt
- CT2 MIT license: https://github.com/OpenNMT/CTranslate2/blob/88e735ac42a2a97c7c10daec4e7ce9db49edf562/LICENSE
- oneDNN3.1.1 license: https://github.com/oneapi-src/oneDNN/blob/v3.1.1/LICENSE
- GNU runtime exception: https://gcc.gnu.org/onlinedocs/libgomp/Copying.html
