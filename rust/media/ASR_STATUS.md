# Native ASR implementation checkpoint

Application oracle: commit `80ede56`, `subtitles.transcribe_to_srt`, installed
FasterWhisper **1.2.1**, CTranslate2 **4.9.1**, ONNX Runtime **1.32.0**. Native
`ct2rs-sys` **0.12.0** vendors CTranslate2 **4.9.2**. This version difference is
explicit and must be judged at the recorded output boundary, not assumed equal.

## Implemented paths

`src/models/asr.rs` owns the native orchestration, without Python application
fallback or a whisper.cpp substitution:

- Native raw CTranslate2 Whisper encode/generate, CPU int8 or CUDA float16;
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

Build (CMake/C++ compiler required; installed CMake into `.venv` on Cloud):

```sh
PATH="$PWD/.venv/bin:$PATH" cargo build --manifest-path rust/media/Cargo.toml \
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

Actual model inference/SRT parity has **not passed locally**: Cloud Hub CONNECT
requests are denied and no Whisper `model.bin` is installed. CI with official Hub
access must execute the real corpus. The local Python VAD oracle was exercised
with injected probability sequences to establish chunk/timestamp fixtures; that
does not prove speech inference or recognition correctness.

The native build/check and algorithm tests are still being completed. No Windows
or CUDA acceptance is claimed. CUDA is a distinct `native-asr-cuda` build with
CUDA/cuDNN runtime requirements; a CPU fallback is not substituted for a requested
CUDA job.

NumPy and Rust FFT/log/matrix implementations can differ in intermediate float32
rounding (the reference zero-energy log-mel floor is -1.5000002). Internal feature
bit identity is not claimed. Exact application SRT equivalence on model/audio
recordings remains the acceptance boundary; observed output differences are
blockers and must not be hidden by tolerances or alternate transcription engines.

Current feature-extraction constants match the standard official Whisper model
configuration (16 kHz, FFT 400, hop 160, 30 seconds, model-reported mel count).
Nonstandard `preprocessor_config.json` overrides and implicit fallback download of
a missing tokenizer must be addressed before claiming every custom converted
model supported by the original library. The normal shipped model selector and
official model corpus must remain available.

Primary sources read: installed `faster_whisper/transcribe.py`, `vad.py`,
`feature_extractor.py`, `tokenizer.py`, `utils.py`; upstream
https://github.com/SYSTRAN/faster-whisper/tree/v1.2.1/faster_whisper ; raw engine
https://github.com/jkawamoto/ctranslate2-rs/tree/main/ct2rs-sys ; native model API
https://github.com/OpenNMT/CTranslate2/blob/master/include/ctranslate2/models/whisper.h .
