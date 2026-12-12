# Native media/model Windows bundle

This is the reproducible CPU build and package contract, not a claim that Windows
inference or SAPI voice acceptance has passed. Linux currently passes all ten
immutable OCR images exactly against two stable original runs. Windows must run
the same corpus and real render/SAPI checks before release. The original Python
application is not a runtime dependency. The explicitly retained standalone
F2/yt-dlp engines may themselves contain Python.

## Build the same image engine

Use x64 Windows, Visual Studio 2022 C++ build tools, the Windows SDK, CMake,
Ninja, LLVM/libclang, Rust 1.100.1 MSVC and FFmpeg/FFprobe. Run from an x64
Developer PowerShell. Keep the Cargo.lock files. The Linux reference uses OpenCV
5.1.0 with Intel IPP 2026.1.0; another version is rejected because OpenCV 4.10
changed perspective-crop pixels and three recognition confidences on this corpus.

Download `https://github.com/opencv/opencv/archive/refs/tags/5.1.0.tar.gz` and
verify SHA256
`638c1dae7e37e45afea21aa217dc667ad7cf57acc66cdf652c074f1e0e5ad6d2` before extraction.
The annotated tag resolves to commit `e4f78fbcf1a773fbed69e14500e8b734963eb585`.
Use the following equivalent of `ci/build-opencv.sh` (choose absolute paths):

```powershell
$source = 'C:/native/opencv-5.1.0'
$build = 'C:/native/opencv-build'
$install = 'C:/native/opencv-install'
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cmake -S $source -B $build -G Ninja `
  -DCMAKE_BUILD_TYPE=Release "-DCMAKE_INSTALL_PREFIX=$install" `
  -DBUILD_LIST=core,imgproc,geometry -DBUILD_SHARED_LIBS=ON `
  -DBUILD_WITH_STATIC_CRT=ON -DCMAKE_POLICY_DEFAULT_CMP0091=NEW `
  -DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded `
  -DBUILD_TESTS=OFF -DBUILD_PERF_TESTS=OFF -DBUILD_EXAMPLES=OFF `
  -DBUILD_opencv_python3=OFF -DBUILD_opencv_python2=OFF `
  -DWITH_IPP=ON -DWITH_OPENCL=ON -DWITH_TBB=OFF `
  -DWITH_FFMPEG=OFF -DWITH_V4L=OFF -DWITH_GTK=OFF -DWITH_QT=OFF `
  -DCPU_BASELINE=SSE3 `
  -DCPU_DISPATCH=SSE4_1,SSE4_2,AVX,FP16,AVX2,AVX_VNNI,AVX512_SKX,AVX512_CLX
cmake --build $build --parallel 2
cmake --install $build
$env:OPENCV_INCLUDE_PATHS = "$install/include/opencv5"
# Inspect the install tree: generator/compiler can change the lib subdirectory.
$env:OPENCV_LINK_PATHS = "$install/x64/vc17/lib"
$env:OPENCV_LINK_LIBS = 'opencv_core510,opencv_imgproc510,opencv_geometry510'
$env:LIBCLANG_PATH = 'C:/Program Files/LLVM/bin'
$env:PATH = "$install/x64/vc17/bin;C:/Program Files/LLVM/bin;$env:PATH"
cargo build --locked --release --target x86_64-pc-windows-msvc `
  --manifest-path rust/app/Cargo.toml --features native-models
```

Check actual `.lib` filenames and OpenCV install paths before assigning the two
link variables; do not substitute another image engine. Check
`opencv_version --verbose` for 5.1.0, IPP 2026.1.0 and enabled IPP. CTranslate2
4.9.2 is compiled by `ct2rs-sys` 0.12.0 with the CPU RUY backend; it needs CMake
and a matching MSVC C++ runtime. Its Windows build explicitly selects `/MT`, so
Rust and CXX glue must use `+crt-static`. OpenCV shared builds ignore
`BUILD_WITH_STATIC_CRT` by itself: CMP0091 NEW and
`CMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded` explicitly align the DLLs. Inspect
actual Ninja `/MT` compile commands as the packaging script does. `flate2`
deliberately uses C zlib. FreeType is
bundled by its Rust dependency. Do not enable every Cargo feature indiscriminately:
`native-asr-cuda` is a separate GPU build requiring tested CUDA/cuDNN and matching
DLLs; a CPU fallback must not hide an unavailable requested GPU.

## Runtime layout and discovery

Place OpenCV DLLs and their dependent DLLs **beside the application executable**,
since Windows must load these linked dependencies before Rust discovery runs.
Copy all installed `opencv_*.dll` needed by core/imgproc/geometry, including flann
when linked. Inspect `dumpbin /DEPENDENTS` recursively and fail the package check
on an unresolved non-system dependency. Preserve Microsoft runtime redistributable
terms; install or package the supported x64 VC++ runtime as required.

A supported layout is:

```text
douyinhehepro.exe
opencv_core510.dll / opencv_imgproc510.dll / opencv_geometry510.dll / ...
bin/onnxruntime.dll
bin/ffmpeg.exe
bin/ffprobe.exe
bin/DouyinF2Worker.exe
bin/F2Engine.exe
bin/yt-dlp.exe
models/ocr/PP-OCRv6_det_small.onnx
models/ocr/ch_ppocr_mobile_v2.0_cls_mobile.onnx
models/ocr/PP-OCRv6_rec_small.onnx
models/asr/silero_vad_v6.onnx
licenses/...   (every engine, model, font and dependency notice)
```

ONNX Runtime 1.32.0 CPU x64 must be used for this proof, along with any DLLs in its
release package such as `onnxruntime_providers_shared.dll`. `discover_onnx_runtime`
searches `ORT_DYLIB_PATH`, then application bin/lib/root and user tools. OCR and
ASR deliberately share one ORT environment; changing an initialized library
requires restarting. OCR discovery checks models, models/ocr, assets/models/ocr,
assets/ocr and user models. An explicitly configured folder is honored and a
missing/wrong model raises a clear error. The dictionary is embedded in the
recognizer metadata; `ppocrv6_keys.txt` is not required. VAD discovery independently
checks application models/asr and other documented model locations; it does not
assume the OCR folder contains ASR models.

Whisper model weights are downloaded by the native pinned-revision model manager
into the user cache, or supplied as a complete local CTranslate2 model folder.
`resolve_model_revision` verifies immutable revision, size, LFS SHA256/Git blob
SHA1 and stages atomically. Keep config/tokenizer/vocabulary/preprocessor files
with weights. The model-specific license is part of its redistribution record.

| Required model | Bytes | SHA256 |
|---|---:|---|
| PP-OCRv6_det_small.onnx | 9929594 | 090f04abcd9d9a7498bc4ebf677e4cb9bdce1fe4197ddb7e529f1ef44e1ff94f |
| ch_ppocr_mobile_v2.0_cls_mobile.onnx | 585532 | e47acedf663230f8863ff1ab0e64dd2d82b838fceb5957146dab185a89d6215c |
| PP-OCRv6_rec_small.onnx | 21234383 | 6f327246b50388f3c176ae304bd95767ea6dc0c9ae92153ef8cbe210b3c14884 |
| silero_vad_v6.onnx | 1245151 | 4cbf549b8326f60f80f2536d9eefeb450a9abe83365a098031c89719f1be17d2 |

## Notices and redistribution inventory

Record exact origin, version, SHA256 and license files for each distributed file;
copy upstream notices rather than replacing them with this table. Model licenses
are separate from inference library licenses. The GitHub `MODEL_LICENSES.md` link returned 404 during initial research. The
installed **3.10.0 wheel** does include the full model-specific notice, with all
three matching SHA256 values; its exact text and Apache license are preserved in
`licenses/rapidocr-3.10.0/` with a provenance hash manifest. Include both with
redistributed models.

| Component | Upstream/license record | Packaging requirement |
|---|---|---|
| OpenCV | https://github.com/opencv/opencv/blob/5.1.0/LICENSE (Apache-2.0) | Copy the full installed `share/licenses/opencv5` tree, including bundled Intel IPP EULAs and third-party notices; preserve build information. |
| ONNX Runtime | https://github.com/microsoft/onnxruntime/blob/main/LICENSE (MIT) | Copy release LICENSE and ThirdPartyNotices with the exact DLLs. |
| RapidOCR code/config | https://github.com/RapidAI/RapidOCR/blob/main/LICENSE (Apache-2.0) | Runtime does not embed its Python code. Retain provenance of the pinned wheel and three assets. |
| Paddle OCR weights | https://github.com/PaddlePaddle/PaddleOCR (Apache-2.0 project) | The wheel notice `licenses/rapidocr-3.10.0/MODEL_LICENSES.md` explicitly covers all three exact hashes under Apache-2.0, separately attributes Baidu/PaddleOCR, and records official model cards/source URLs and conversion attribution. Distribute it together with LICENSE; preserve any added upstream NOTICE. |
| CTranslate2 / ct2rs-sys | https://github.com/OpenNMT/CTranslate2/blob/master/LICENSE and https://github.com/jkawamoto/ctranslate2-rs (MIT) | Include native backend dependency notices, including RUY. |
| Silero VAD | https://github.com/snakers4/silero-vad/blob/master/LICENSE (MIT) | Keep license with the pinned v6 model. |
| Whisper weights | https://github.com/openai/whisper/blob/main/LICENSE (MIT); actual converted repository model card | Preserve the selected model's card/revision and conversion repository notices. |
| FreeType / HarfBuzz/Rustybuzz / Clipper | https://freetype.org/license.html; https://github.com/harfbuzz/rustybuzz; https://www.angusj.com/delphi/clipper.php | Include the exact locked crates' licenses and native bundled notices (FreeType FTL/GPL choice documented). |
| FFmpeg/FFprobe | https://github.com/FFmpeg/FFmpeg/blob/master/LICENSE.md | License depends on the selected build; retain `-buildconf`, licenses and corresponding source obligations, including x264 GPL where enabled. |
| F2 standalone | https://github.com/Johnserf-Seed/f2/blob/main/LICENSE (Apache-2.0) | Include its actual frozen Python/native dependencies and notices. |
| yt-dlp standalone | https://github.com/yt-dlp/yt-dlp#license | Source is Unlicense; distributed PyInstaller executables can contain GPLv3+ components. Inventory the actual executable. |
| Piper optional engine/model | https://github.com/OHF-Voice/piper1-gpl/blob/main/docs/LICENSING.md | Actual engine and voice-specific terms apply; do not assume legacy MIT terms. |
| SAPI / Windows fonts | Windows OS facilities and installed voices | Do not redistribute proprietary Microsoft fonts or voices. Keep user-installed voice selection; test Vietnamese voice and missing-voice paths on Windows. |
| Reference-only DejaVu font | `../reference/media/fonts/LICENSE.txt` (Bitstream Vera + public-domain DejaVu changes) | Only migration tests pin this fixture font to compare the unchanged Linux recordings on Windows. Application font selection still follows the original platform policy. |

## Release acceptance

Run `cargo test --locked --manifest-path rust/media/Cargo.toml --features
native-ocr,native-asr,test-fixtures` with explicit model/runtime paths and the same
FFmpeg build. Run `ci/verify-ocr.py` against the unchanged original twice and
immutable ten-frame corpus, then exact Whisper SRT/VAD comparisons. Also run
`python rust/media/ci/verify-layout.py --binary <media_oracle.exe> --report
<layout-platform.json>` with the unchanged Python reference installed and
`DOUYINHEHE_FONT` unset. This checks 144 original inputs against the actual
Windows default font twice, separately from the portable DejaVu golden replay. Inspect both
application startup and actual embedded playback on a clean Windows runner.
Exercise SAPI file synthesis with an installed Vietnamese voice, cancellation,
missing voice and preexisting output protection. Capture DLL provenance,
`opencv_version --verbose`, FFmpeg configuration, model digests and all reports.
No compilation-only result establishes Windows OCR, speech or full product parity.
