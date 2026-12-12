# Native ASR implementation checkpoint

Current candidate: the pinned official CTranslate2 **4.9.1** native library is
called through the independently reviewed C ABI2 adapter in `../ct2-engine`.
Direct integer prompts preserve full vocabulary IDs; the legacy Rust vocabulary
loader has been removed and its eight-test scope now uses the actual SDK reader.
The standalone engine has no Python-runtime import. Rust retains transcription,
VAD, timestamp, fallback and cancellation control. Native frontend arithmetic is
unchanged at this checkpoint; the separate `../asr-math` experiment is not wired.
Weighted original/native SRT comparison and Windows execution must pass in CI.
The earlier 4.9.2/RUY diagnostics below remain historical failure evidence.

Application oracle: commit `80ede56`, `subtitles.transcribe_to_srt`, installed
FasterWhisper **1.2.1**, CTranslate2 **4.9.1**, ONNX Runtime **1.32.0**. Current
native code uses the exact official **4.9.1** engine through `rust/ct2-engine`'s
owned C ABI shim and public headers. Rust retains all application orchestration;
no Python runtime is loaded. The prior4.9.2/RUY failures below remain historical
evidence. Actual4.9.1 model/tensor acceptance is the next CI gate, still open.

## Implemented paths

`src/models/asr.rs` owns the native orchestration, without Python application
fallback or a whisper.cpp substitution:

- Native public integer-prompt CTranslate2 Whisper encode/generate, CPU int8 or CUDA float16;
  model cache capacity one and a lock held until lazy-equivalent inference is
  consumed, matching the application's original cache and ASR serialization.
- Model alias/local-folder/Hugging Face resolution, including `small`, official
  FasterWhisper aliases and explicit repositories. Files use one immutable Hub
  revision; streamed staging checks cancellation, size, LFS SHA256 or Git blob
  SHA1 before publication. Existing HF snapshot caches and offline mode work.
- 16 kHz mono PCM s16 decoding using the existing FFmpeg engine; float32 signal,
  periodic Hann/center-reflected STFT, Slaney mel filters, 30-second windows.
- The same Silero VAD **v6** model as the installed reference, ORT h/c state,
  10,000-block batching, 0.5/0.35 hysteresis, 2-second silence and 400 ms padding,
  concatenated speech, and original-time restoration at chunk boundaries.
- Mandarin/transcribe prompt, previous-token carry/reset, beam 5; temperature
  fallback 0/0.2/0.4/0.6/0.8/1.0, best-of 5, compression/log-probability/no-speech
  rules and token timestamp splitting. C zlib is selected deliberately for the
  compression-ratio threshold rather than an unverified different compressor.
- Cancellation checks before models/processes/windows/fallback/VAD batches and
  before output; no partial SRT publication; Python round-to-even timestamps,
  blank/no-speech rejection, progress and atomic SRT publication.
- Shared ONNX Runtime environment with OCR, so sequential/mixed OCR/ASR jobs do
  not initialize a second incompatible process environment.

This is not the `ct2rs::Whisper::generate_segments` wrapper: its chunking, alignment
and VAD differ from FasterWhisper's application path. Word timestamps are not
enabled by the original application and no DTW word-alignment claim is made.

## Repeatable acceptance tools

Prepare the pinned native engine (C++17 compiler; MSVC developer shell on Windows)
then build Rust. Windows shim is a separate `/MD` DLL; primitive buffers/owned
registry IDs isolate it from the application's `/MT` C++ dependencies:

```sh
cargo run --locked --manifest-path rust/ct2-engine/tools/Cargo.toml -- \
  --output /absolute/native/ctranslate2 --cache /absolute/wheel-cache
export DOUYINHEHE_CT2_BRIDGE=/absolute/native/ctranslate2/libdouyin_ct2_bridge.so
cargo build --manifest-path rust/media/Cargo.toml \
  --features native-asr --bin asr_oracle
```

Generate synthetic Mandarin (Ubuntu CI: install `espeak-ng`, `ffmpeg`):

```sh
python rust/reference/asr_audio_fixture.py --output-dir /tmp/asr-audio
```

This uses the open-source eSpeak NG `cmn` voice with text authored for the test;
no user microphone, person's recording or canned transcript. It creates short,
paused, >30-second and silent WAVs and records version/hash provenance.

On a runner with official model Hub access, obtain a converted model folder
containing `model.bin`, `config.json`, `tokenizer.json` and `vocabulary.*`. Use the
reference FasterWhisper package's `assets/silero_vad_v6.onnx` and the actual ORT
shared library path. Then run each audio fixture through:

```sh
PYTHONPATH=src python rust/reference/asr_parity.py \
  --rust-binary rust/media/target/debug/asr_oracle \
  --model-dir /path/to/faster-whisper-model \
  --vad-model /path/to/silero_vad_v6.onnx \
  --runtime /path/to/libonnxruntime.so.1.32.0 \
  --audio /tmp/asr-audio/mandarin-pauses.wav --output-dir /tmp/asr-result
```

The original runs twice at the same seed/thread/device setting; instability is
a blocker. The comparison retains exact SRT bytes or error type/message and output
existence, and records hashes of model/tokenizer/VAD/audio plus package versions.
No tolerance, accepted difference or baseline rewrite is used.

## Acceptance still open

Native CTranslate2 bridge compilation/check passed. **Eight** native algorithm/API
tests passed: timestamp splitting/restoration/rounding, VAD hysteresis/padding,
model/cache identity, custom preprocessing and cancellation preserving an existing
chosen SRT and actual SDK vocabulary/BOM/newline/timestamp/duplicate fixtures.
The actual native `asr_oracle` binary was built and ran Silero v6/ORT
inference. Four generated Mandarin/silence VAD cases passed exact boundaries,
each against two stable original runs:

| Fixture | Duration | Original and native speech sample ranges |
|---|---:|---|
| Mandarin short | 18.846375 s | 0–301542 |
| Mandarin pauses | 42.69275 s | 9984–317184; 359680–683084 |
| Mandarin long | 87.3855 s | 0–301312; 343296–649984; 693504–1000192; 1042688–1349888 |
| Silence | 5 s | No speech |

Raw reports are under `/workspace/scratch/asr-vad-mandarin/`; synthetic audio and
hash manifest are under `/workspace/scratch/asr-mandarin-fixtures/`. Silero model
SHA256 is `4cbf549b8326f60f80f2536d9eefeb450a9abe83365a098031c89719f1be17d2`.
This is real VAD inference, not a claim of Whisper recognition correctness.

Actual Whisper model inference/SRT parity has **not passed locally**: Cloud Hub
CONNECT requests are denied and no Whisper `model.bin` is installed. The concrete
`.github/workflows/rust-asr-parity.yml` runs the native model manager against an
immutable official Tiny revision, records every file hash, then compares all four
SRT/error and VAD cases without accepting differences. It preserves evidence and
emits bounded failure annotations. That run must pass before acceptance.

No Windows or CUDA acceptance is claimed. `native-asr-cuda` retains its feature
name; the pinned upstream engine supplies CUDA/FP16 code, with the same external
driver/CUDA/cuDNN requirements as the original. Windows retains the exact upstream
cuDNN dispatcher and preloads verified absolute DLL paths without PATH mutation.
A requested CUDA job never falls back to CPU.

### Original dependency compatibility finding

The original workspace environment contains PyAV **19.0.2**. Its `av.open` removed
the `metadata_errors` keyword still used by FasterWhisper 1.2.1; the original real
audio path therefore raises TypeError before VAD. Those failed comparison reports
remain under `/workspace/scratch/asr-vad-parity/`, unchanged. No original source,
virtual environment or recorded case was edited to hide that failure.

The coordinator explicitly authorized a **separate** working reference environment
at `/workspace/scratch/asr-oracle-compat`, using PyAV **16.1.0**, which satisfies
the original declared `av>=11` dependency. It reuses the unchanged original
FasterWhisper 1.2.1 / CTranslate2 4.9.1 / ORT 1.32.0 application code. The four VAD
passes above refer to this documented compatible environment. They are not a claim
that Rust matches the broken PyAV-19 environment, nor an accepted business-output
difference. CI pins the same compatible reference versions and records its freeze.

NumPy and Rust FFT/log/matrix implementations can differ in intermediate float32
rounding (the reference zero-energy log-mel floor is -1.5000002). Internal feature
bit identity is not claimed. Exact application SRT equivalence on model/audio
recordings remains the acceptance boundary; observed output differences are
blockers and must not be hidden by tolerances or alternate transcription engines.

### Actual official-model CI blocker and controlled diagnostic

Runner execution `48701649007` fetched the official pinned Tiny model through the
native downloader and built the real CPU backend. All four Silero cases and the
short/silence SRT cases passed. Pauses and long audio **failed exact SRT parity**:
pauses should return the original no-speech ValueError, but native produced text;
the long clip's final text and end timestamp differed (69.120 vs 69.160 seconds).
Those are unresolved blockers, not accepted differences. The original stays on
CTranslate2 4.9.1; native's 4.9.2 source and RUY kernel require diagnosis against
the original wheel's MKL build.

The local pauses feature probe has identical VAD chunks and shape (80 × 3942),
but 178589 of 315360 float32 cells differ. Maximum absolute difference is
2.384185791015625e-7, mean 5.6874466268983604e-8. These numbers describe a diagnostic,
not an equivalence tolerance. The Hann window is bit-identical in a direct local
formula probe; scalar matrix accumulation, FFT implementation and NumPy SIMD
logarithm remain distinct arithmetic paths.

`asr_feature_compare.py --original-report ...` now additionally feeds the original
pre-encoder tensor to the native backend, with recorded seed/threads, to distinguish
feature arithmetic from decoding/backend differences. `asr_oracle --features-input`
is an explicit diagnostic boundary; application transcription always computes its
own features. Original and native attempts record token IDs, scores, no-speech
probability and temperature without altering return data. CI still fails ordinary
parity, preserves both reports, and emits bounded diagnostic annotations on failed
cases. No Python feature extractor is called by the product.

After these diagnostics, native build and seven algorithm contracts pass locally;
the model-dimension contract now rejects overflowing derived sizes with ValueError
before allocating. A fresh VAD run on pauses also passes unchanged. The actual
official-model SRT failure still needs a successful runner comparison before ASR
can be accepted.

Runner `48813506811` completed the controlled diagnostic. All four VAD cases and
short/silence SRT cases still passed; pauses/long still failed ordinary exact SRT.
Feeding the original tensor made pauses return the exact original no-speech error,
but its native no-speech probability still differed (0.90762985 vs 0.9114455), so
this does not prove the native backend equivalent. Long original-tensor decoding
hit an independent prompt mapping error on timestamp ID50364. Original and native
own-tensor long text differed (`豬腹瓶` vs `豬蜜瓶`); both ended at69.160 seconds in
this runner's separately generated corpus. The earlier runner's failures remain
separate historical evidence; the expected answer is always derived twice from
the unchanged original within the same run. Full annotations are retained at
`reference/asr-evidence/ci-48813506811-annotations.jsonl`.

The prompt bug is now fixed in source: CTranslate2's full indexed model vocabulary
is used for string prompts, including timestamp names appended by the converter,
instead of assuming every generated ID exists in the text tokenizer JSON. JSON
preference, text/CRLF behavior and timestamp ID retention have native contracts;
all eight ASR contracts and warnings-denied clippy pass. The original missing-text-
tokenizer fallback remains. No actual-model acceptance is claimed before rerunning
the corpus. Encoder-input shapes and SHA256 traces now distinguish original/native/
injected tensor layouts in the next runner comparison.

`reference/asr_feature_stages.py` preserves the controlled local frontend probe.
Original NumPy FFT plus libc hypotf, sequential float32 dot and libc log10f exactly
reproduces the current native pauses tensor, isolating the mismatches to these
three arithmetic stages on that input. Native SVML/OpenBLAS feasibility evidence
is retained under `reference/asr-evidence/svml-probe/`; it does not select a product
implementation or prove Windows dispatch/ABI parity. Product inference still has
no Python runtime fallback and no relaxed output comparisons.

Independent review confirmed a further custom-vocabulary compatibility boundary.
JSON UTF8 BOM and Windows text-mode CRLF/Ctrl-Z preprocessing are now preserved
before loading either vocabulary format; regressions cover the source-derived
Windows expectations, while actual Windows execution still needs its runner.
The string-prompt binding still cannot preserve duplicate vocabulary IDs: a later
ID with the same token spelling round-trips to the first ID. Such files are not
rejected and the difference is not accepted or waived. Direct CTranslate2 integer
prompt FFI is the expected corrective path after the current kernel diagnostic;
custom-model parity remains explicitly open. See the independent actual-C++
fixtures under `rust/research/native-contract-probes/asr-vocabulary/`.

Feature extraction reads the same supported `preprocessor_config.json` fields
(feature size, sample rate, FFT, hop and chunk length), with the original defaults
and malformed-JSON fallback. Missing tokenizer files use the original OpenAI
Tiny/Tiny.en multilingual-aware fallback repository and native verified cache/
download path. These custom-model branches have code and configuration contracts;
real custom-model inference still requires corpus acceptance alongside standard
official-model inference.

Primary sources read: installed `faster_whisper/transcribe.py`, `vad.py`,
`feature_extractor.py`, `tokenizer.py`, `utils.py`; upstream
https://github.com/SYSTRAN/faster-whisper/tree/v1.2.1/faster_whisper ; raw engine
https://github.com/jkawamoto/ctranslate2-rs/tree/main/ct2rs-sys ; native model API
https://github.com/OpenNMT/CTranslate2/blob/master/include/ctranslate2/models/whisper.h .


## Current native math integration checkpoint (Dec12)

This supersedes the earlier active-backend statements while preserving their
failure history. `rust/ct2-engine` now uses official standalone CTranslate2 4.9.1
and integer prompt/result APIs through reviewed C ABI2. In actual runner
48930854940,7/8 VAD/SRT cases passed; only short Mandarin remained different with
our earlier frontend. Injecting the unchanged original tensor then matched token
IDs, score, no-speech probability and encoder SHA exactly. The duplicate-token
string API limitation is removed by the direct integer API.

The candidate now computes its own features with `rust/asr-math`, using verified
NumPy2.5.5 native OpenBLAS and the original platform-specific log/complex dispatch,
without a Python runtime. Original sources and frozen corpus remain unchanged.
Independent Linux arithmetic checks pass70cases (64 exact-bit tensors,6 exact
errors),4 capacity-panic repros, nonfinite propagation, cancellation and160
concurrent BLAS calls. Provenance distinguishes refreshed checks from historical
six-profile/380-kernel/codec runs; see `../asr-math/evidence/frozen-source.json`.

Integrated native-asr10tests, all-target clippy and binary build pass. The actual
FFmpeg/Silero/frontend path matches all4local WAV tensors bit for bit against two
stable original runs:150800/315360/610960/80cells. Runtime default/explicit-profile
checks and5altered-manifest rejection probes pass on Linux. Evidence and source
hashes: `../reference/asr-evidence/integrated-math/`.

Weighted model/SRT acceptance and Windows math/clean-ZIP loading still require
new CI results. One concrete malformed configuration remains unresolved:
`n_fft=usizeMAX` gives an empty80x0 filter in the original constructor, then
ValueError `Maximum allowed size exceeded` at extraction; the native bound rejects
it earlier with the array-too-big message. This is recorded, not waived or counted
as exact. No whole-application or all-custom-model claim follows from these checks.

## Subsequent verification

Linux CI run 48993563882 passed all eight exact weighted ASR and VAD cases.
The subsequent giant FFT repair reproduces the original empty filter shape and
final extraction error without a giant allocation. Evidence includes 48 new
paired boundary cases, 58 independently reviewed outcomes, the unchanged 70
math cases and the actual native ASR CLI error. See
`../asr-math/evidence/giant-fft/`. The Windows weighted workflow separately
checks its platform's original and native outputs on the same authored corpus.
