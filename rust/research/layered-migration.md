# Layered Rust migration

PR #21 preserves the integrated experiment and its evidence. Start the smaller
PRs from the current main branch. Keep the Python app as the default while each
Rust layer gains tests against the same inputs. A passing comparison in one
layer authorizes review of that layer, not an application cutover.

| Order | Scope | Evidence before switching callers |
| --- | --- | --- |
| 1 | Affiliate metrics and numeric rules, then the rest of deterministic domain logic | Exact values, types, ordering and errors from fresh Python runs on the same cases |
| 2 | Storage and durable state | Exact identity, SHA-256, SQLite compatibility in both directions, versioned assets and rollback |
| 3 | Media and FFmpeg, then OCR | The same media inputs, validated geometry and outputs, release runtime loading and cancellation |
| 4 | egui | The nine real workflows using already reviewed layers, isolated shadow submissions and native packaging |
| 5 | ASR | Frozen model, release binaries and an approved transcript-quality and timing gate |

Keep F2 and yt-dlp as external processes. A temporary FasterWhisper worker can
keep subtitles available during the ASR migration. If enabled, it should be an
explicit backend with a versioned input/output contract, cancellation and an
explicit dependency declaration. The native ASR branch remains an experiment
until it has the agreed evidence. Shadow runs use private outputs and must not
duplicate third-party publishes or writes to a user's existing workspace.

## ASR acceptance proposal

The four authored Mandarin clips are an integration smoke corpus. They cover
inference, VAD and silence, but do not establish recognition quality on
recorded voices, background audio, accents or other model sizes. Keep their
existing exact comparison as diagnostic evidence. A quality gate should
compare the candidate and the same-profile Python baseline against independent
human transcripts, never use the Python output as the ground truth.

Use a versioned, consented corpus with short and long Mandarin clips, different
voices and recording conditions, and silence. Pin corpus hashes, reference
transcripts and times, model revision, text normalization and word segmenter.
Report micro-averaged CER for Mandarin and WER under the pinned segmentation.
Proposed starting criterion is no aggregate regression against Python on
either measure. Report per-clip and per-condition results so a regression in a
noisy or quiet subset cannot disappear in the aggregate.

Align corresponding utterances by text and report subtitle start/end absolute
errors, unmatched utterances and invalid intervals. A starting threshold to
review is p95 at most 250 ms and maximum at most 500 ms relative to human
annotations, with explicit counts of missing or extra utterances. Silence,
error handling and successful output publication are checked independently.
These numbers are a proposal, not a CI threshold or an agreed waiver. Evaluate
both implementations on the corpus before selecting thresholds.

The initial CI change builds the same release ASR oracle and native feature
set as the Windows packaging script, uses Rust 1.100.1, pins the model to
`d90ca5fe260221311c53c58e660288d3deb8d356` and checks the Hub returns that exact
revision. See the independently published
[model catalog](https://github.com/SubtitleEdit/subtitleedit/blob/86f6e7a8f23b317bf19828d97c85da89033b0bd8/src/libuilogic/AudioToText/WhisperCTranslate2Model.cs#L53).
CI runs the C ABI ownership tests in release on both platforms. The Windows
shim and the upstream engine use /MD; the Rust app uses a separate static CRT
and exchanges owned handles or caller-supplied buffers through the shim.
Release recognition reports still need to pass on actual runners.

## Evidence and integrity

The 224 identity cases compare deterministic serialization. They do not cover
timestamp collisions in the separate verification path. For publishing, a
hash checked at the end of the network stream prevents scheduling on mismatch
but can send changed bytes to the remote server. It does not satisfy the
existing requirement to reject before network use. Evaluate a private snapshot
created and SHA-256 verified in one source read, then upload that verified
snapshot rather than reopen the mutable source path. This reads the snapshot
once for upload and consumes temporary storage. The old two-verification
proposal remains available for review.

Keep compact fixture inputs, regression tests, pins, hashes and summaries in
the small PRs. Large transcripts and repeated build logs belong in CI artifacts
with explicit retention. Existing evidence on the integrated branch remains
available while the small PRs are prepared.
