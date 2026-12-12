# Isolated native ASR feature mathematics

This crate implements the unchanged FasterWhisper1.2.1/NumPy2.5.5 feature
boundary. Its arithmetic was verified in isolation before application integration,
after the exact CTranslate24.9.1 backend matched the original with an injected
original feature tensor. The application supplies a verified native-only runtime
through `tools/` and its media adapter. Original sources and frozen recordings
remain unchanged. Integrated model/SRT acceptance is recorded separately.

`extract(audio: &[f32], config: &FeatureConfig, blas: &NativeBlas,
dispatch: &Dispatch, check: &dyn Fn() -> Result<()>) -> Result<FeatureTensor>`
accepts actual concatenated mono PCM and returns owned row-major `[mel, frame]`
float32 values. All five existing configuration fields are retained. Cancellation
is checked during hashing, FFT frames and between native math stages.

Construct the backend with `NativeBlas::load(BlasAsset { path, sha256 }, check)`
and the CPU profile with `Dispatch::detect()`. `NativeBlas::load` takes the asset
by value. Native asset discovery/download and packaging are owned by the caller;
the crate does not search Python installations or invoke Python. `MathError`
retains public `kind`/`message` fields so the caller can preserve original errors.
Zero `chunk_length` is accepted by this arithmetic API; zero hop/rate/FFT and
zero feature-size extraction preserve the confirmed original error categories
and messages. Application transcription policy remains separate.

The frontend constructs periodic Hann/mel filters and centered reflected FFT
windows itself. RustFFT6.4.1 computes the double-precision FFT before complex64
casting. Complex absolute follows NumPy SIMD FMA/scalar iteration, including
signed zeros, special values, tails and strided inputs. Native ILP64 OpenBLAS
receives the same C-filter × Fortran-power matrix layout, including NumPy's
separate GEMV/DOT/scalar paths for singleton matrix dimensions. Logarithms use the exact
pinned BSD SVML function only on Linux x86_64 V4; NumPy's other-platform/CPU path
uses platform `log10f`. Runtime CPUID and NumPy dispatch-group disables gate AVX512;
callers cannot construct a forged dispatch profile.

There is no Python runtime call in the library/binary. The native OpenBLAS file
is loaded directly after a digest check, retains its handle throughout calls,
and is checked for the expected version/ILP64 ABI. The wheel is only an asset
container; shipping must extract the native component plus full notices.
`ASSETS.json` pins the demonstrated Linux wheel, native library and SVML source.
The recorded native library depends on libc/libm/libpthread, not libpython.
The complete NumPy/OpenBLAS/GCC runtime notices and SVML BSD license are retained.

## Exact evidence

The unchanged original runs twice at runtime. No original tensor is an input to
the native computation, no tolerance/rounding/normalization of expected answers
is applied, and errors are compared by kind/message.

- Four authored WAVs (short/paused/>30seconds/silent): all final tensor bits match.
- Every raw mel-filter and Hann bit matches, including filter[0,0] negative zero.
- 128mel large-v3 profile and valid40mel/22050Hz/FFT256/hop128/chunk5 profile: all
  four WAVs match. FFT512/hop200/chunk20 matches three speech tensors and the
  original's exact zero-frame silence ValueError; that case is not skipped.
- V3 and baseline dispatch fallback runs match the same four default WAVs.
- 380 fresh kernel cases cover five dispatch environments, vector tails,
  positive/zero/reversed strides, zeros, infinities and NaNs; all compared bits match.
- Authored speech derivatives AAC48k stereo and MP344.1k: actual current native
  FFmpeg s16/16k/mono argv produces the same PCM counts/bits as PyAV16.1; original
  and native PCM both produce identical untrimmed feature tensors. This finding
  does not claim all codecs/FFmpeg versions or ASR inference passed.

The comparison drivers remove native output files before invoking a child and
reject inconsistent child exit/error metadata. Kernel group reports must come
from successful current child executions; stale reports cannot satisfy a rerun.
Independent boundary and negative verifier review is recorded separately.
Buffer allocations now validate the actual float64/complex intermediate byte
capacity and return typed errors through `try_reserve_exact`; four concrete
capacity-overflow regressions return errors without allocating oversized data.
NumPy maximum/reduction semantics preserve nonfinite public PCM: NaN and either
infinity each produce 80 exact NaNs, verified by raw uint32 comparison.
Finite normalized-S16 input arithmetic remains unchanged.

The giant-FFT boundary also preserves the pinned x86_64 NumPy `rfftfreq`/`arange`
length conversion. Bin counts first round through binary64; values rounding to
the signed 64-bit limit produce an empty range in the original native wheel.
The constructor therefore permits empty filters in that interval, while feature
extraction returns the original Hann-window `ValueError: Maximum allowed size
exceeded`. Native code models the conversion without creating an oversized
array. Intermediate bounds include the float64 `(feature_size + 2) × bins` ramps.
The existing 70 cases remain exact, 48 new paired cases pass, and independent
review confirms 58 further boundary/error-order outcomes. See
`evidence/giant-fft/`; prior failed evidence remains unchanged. Actual Windows
conversion and CRT scalar arithmetic acceptance require the runner matrix.

Captured reports are in `evidence/`; raw generated input/tensor files stay in the
chosen scratch output directory. The pre-fix signed-zero report is preserved as
failed evidence rather than replaced or waived. Python scripts under `ci/` are
migration-only original/reference tools and do not ship as application runtime.

Reproduce using the compatible unchanged reference environment (PyAV16.1.0):

```sh
cargo build --locked --release --manifest-path rust/asr-math/Cargo.toml
python rust/asr-math/ci/compare_features.py --binary <math_oracle> \
  --blas <pinned-native-openblas> --vad <silero_vad_v6.onnx> \
  --fixtures <authored-four-WAV-folder> --output <scratch-result>
python rust/asr-math/ci/compare_kernels.py --binary <math_oracle> --output <report.json>
python rust/asr-math/ci/compare_codecs.py --binary <math_oracle> \
  --blas <pinned-native-openblas> --source <authored-pauses.wav> --output <scratch-codecs>
```

## Limits of the arithmetic evidence

Acceptance so far is Linux x86_64 on the recorded native asset/runtime. Windows
uses NumPy's scalar-log branch (SVML is enabled by NumPy only on Linux), but its
native BLAS asset and tensor corpus must still be exercised on Windows. Other
architectures and OpenBLAS/NumPy versions are not accepted by these reports.
The source follows the original ASR's relevant matrix layout, not a replacement
for every NumPy matrix API. No complete ASR/SRT, GPU or whole-application claim
follows from the feature proof. The arithmetic reports do not establish runtime-builder, loading or packaging acceptance; those checks are separate.

`evidence/frozen-source.json` records the reviewed library, release oracle and
comparison-driver hashes for the refreshed exact reports. The independent
reviewers found singleton BLAS dispatch, zero-configuration compatibility,
stale-result verification, buffer byte-capacity and nonfinite reduction defects
before acceptance; each was repaired without weakening the comparisons.
`evidence/pre-boundary-source.json` retains the earlier complete six-profile,
kernel and codec proof provenance. The final bounded repair reruns default WAVs,
all independent boundary cases and the new nonfinite cases; the earlier reports
are historical evidence rather than claims of fresh execution by the new binary.
