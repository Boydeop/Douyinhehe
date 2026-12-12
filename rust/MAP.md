# Douyinhehe: whole-application Rust migration

Status: native implementation and finite parity checkpoints completed; full ASR, Windows packaging and whole-app acceptance remain open.
Reference: `80ede5664f4b3b0d37368019853272dd572626df` on `main`.
Working branch: `rewrite/rust-feature-parity`.

## Goal and acceptance contract

Rewrite all application logic and desktop workflows in Rust while retaining every existing feature. Keep the Python implementation runnable as the behavior oracle until the replacement passes the cutover gates. No placeholder pages, static-image replacement for video playback, silently dropped optional features, weakened tests, accepted mismatches or unverified claims of parity.

The user has already specified the complete feature scope. No question about dropping features is needed. The user approved external F2/yt-dlp engines, egui desktop UI and autonomous execution; see [DECISIONS.md](DECISIONS.md).

The application contains **51 Python modules / 8,177 lines**. The freshly rerun reference suite passes **262 tests**. `rust-anything` 5.2.0 also counts helper scripts and uses its own line/test-file accounting; these counts are not interchangeable.

## Tooling and limits of automatic analysis

Sources: the user-invoked [skill](https://github.com/erkamyaman/rust-anything/blob/78f84efb25549b76869c363a20f0f7173f972236/skills/rust-anything/SKILL.md), its [whole-app workflow](https://github.com/erkamyaman/rust-anything/blob/78f84efb25549b76869c363a20f0f7173f972236/skills/rust-anything/whole-app.md), and [Python porting rules](https://github.com/erkamyaman/rust-anything/blob/78f84efb25549b76869c363a20f0f7173f972236/skills/rust-anything/languages/python.md).

Prepared on the selected Cloud computer: Rust/Cargo 1.100.1, rustfmt, clippy and `rust-anything` 5.2.0. Installation is workspace-local. CLI commands work without modifying the protected agent configuration or restarting the session. Doctor reports optional runtimes and the Codex MCP/skill registration absent; the skill has been read explicitly and the CLI is used directly. Its bubblewrap sandbox is unavailable in the nested Cloud sandbox, so do not claim recordings ran with `--sandbox`.

- [Generated analysis](research/rust-anything-analysis.json) and [generated plan](research/rust-anything-plan.md) are evidence, not the final architecture.
- Automatic analysis sees CLI entry points, groups the app/controllers into a large import cycle, and reports **zero UI files**. The application is actually a nine-page desktop app. CLI replay alone cannot establish GUI equivalence.
- A source file can be bridged independently (confirmed with `bridge --help`), allowing tested leaf-first migration despite coarse package grouping. The core/controller cycle must not be papered over with permanent Python glue.
- Initial `obligations --check`: **916 uncovered obligations + 6 unattested families = 922 blockers**, zero waivers, attestations or bindings. No unit crates/recordings exist yet. [Machine-readable baseline](research/standing-baseline.json).
- GUI interaction, audio/video playback, installed voices, live services and Windows packaging require additional explicit acceptance evidence beyond the detected obligation registry.

## Approved architecture

One Cargo workspace under `rust/`, a reusable core and a native desktop application. Use `eframe/egui` for Rust UI code, typed application state/actions and immutable job inputs, a bounded background runtime with typed completion messages, and a separate media playback adapter. Preserve native file dialogs, Vietnamese/Chinese text, keyboard shortcuts, both themes and all nine feature pages.

Keep FFmpeg/FFprobe as native bundled engines. Prove synchronized playback/audio/seek/close on Windows before committing to the GUI backend. Do not substitute still frames or shelling out to an external video-player window for embedded playback. GUI spike failure blocks that architecture choice.

Use SQLite-compatible storage (`rusqlite`), HTTP (`reqwest`), explicit Python-compatible serialized identities and Decimal semantics, OS credential interoperability and the same local project/manifest/SRT/receipt formats. Research citations and limitations are in [research](research/).

## Complete migration waves

| Wave | Existing modules / capability | Rust target and required evidence | Status |
|---|---|---|---|
| 0 | `affiliate.py`; core value/error semantics | First bridge: `Metrics` / `as_dict`, temporary `--end-state scaffold`. Record generated and existing-test inputs, valid/invalid counters, zero division, non-finite commission, exact Python rounding and Unicode/error behavior. Pass diff, gate, benchmark and fresh review before claiming completion. | Implemented; fresh331-case exact gate and independent review pass |
| 1 | `affiliate_reports`, `glossary`, `cta_presets`, subtitle value/parser/QC rules, `video_geometry`, `overlay_layout` | Deterministic domain modules; Unicode code points, ordered outputs, two distinct monetary rounding policies, SAR/rotation and measured full-text CTA fit. Preserve errors and limits, not just happy paths. | Implemented; domain1228/media261 exact gates and fresh review pass |
| 2 | `core`, `credentials`, `file_ops`, `assets`, `projects`, `submissions`, `resources`, `logging_support`, `tasks`, `requests`, `processes` | Existing SQLite/settings/project/cache/secret compatibility; non-overwriting staged publish/rollback; content fingerprints and submission dedup identities; cancellation/partial success and current/saving/saved revisions. Keep duplicate remote-post prevention. | Implemented; identity224/projects53/redaction239 exact gates; Windows same-length hash integrity investigation open |
| 3 | `media`, `studio_engine`, remaining `editor_ops`, `batch`, `delivery`, `subtitle_qc` rendering | Real FFmpeg preview/export/masks/CTA/SRT/narration, common geometry, per-clip batch edits, manifest CSV/JSON, queue retry/recovery and provenance. Verify decoded pixels/audio/FFprobe output and source integrity. | Implemented; recorded geometry/layout and real FFmpeg checks pass; extracted Windows product acceptance open |
| 4 | `publisher`, `postiz_contracts`, `channel_settings`, `subtitles` network/model paths, `tts_adapters`, `ocr_support`, `downloader`, `diagnostics`, F2 worker protocol | Postiz schemas/upload/schedule/receipts; Gemini Free Tier opt-in, bounded batches/cache/quota stops; CTranslate2-compatible ASR, bundled OCR preprocessing/inference/postprocessing; Windows SAPI and Piper; real download routing/fallback/diagnostics/updater. External-engine decision must be settled first. | Implemented; integrations63 exact, OCR CI success; exact ASR frontend integration/model rerun open; Windows native voice acceptance distinct |
| 5 | `app`, `editor_workspace`, `studio_ui`, `table_models`, `async_tables`, `workers`, `ui_actions`, `ui_theme`, `theme`, `view_contracts`, all controllers | All nine populated desktop pages and complete embedded player; stateful editing/project/close behavior; modal save decisions; background paged tables; stale callback rejection; task/log panels; search/shortcuts/themes/DPI. New GUI tests must exercise behavior covered by the original Qt tests. | Implemented;23 desktop tests, actual page captures and Windows embedded playback at100/125/150percent DPI pass; final product acceptance open |
| 6 | `__main__`, `__init__`, `launcher.py`, scripts, build/release workflows, bundled assets/licenses | Preserve CLI flags/self-tests/doctor, Windows portable build, offline OCR/render smoke, component inventory/checksum and a machine without installed Python. Port developer helper utilities and CI checks; preserve examples and docs. Unit gates, app replay, GUI evidence and obligations must all pass before lift/cutover. | Implemented; CLI replay and native helper contracts pass on Linux; actual Windows ZIP/cutover/registry lift open |

Some waves contain independent modules and may use isolated research/implementation agents as the skill directs. All edits require a path claim first; wiring and app replay remain sequential. A fresh agent reviews each completed port.

## Desktop feature coverage (none may disappear)

| Page | Required behavior |
|---|---|
| Khám phá | Chinese niche keywords, manual opportunity score, saved source library and background pagination |
| Tải Douyin | URL/profile detection, multi-link/profile modes, rights confirmation, engine selection/fallback rules, cancellation/verified partial results/history, doctor/update/redacted diagnostics, import to Studio |
| Studio chỉnh sửa | Unique multi-clip library, real embedded playback/audio/seek and IN/OUT, per-clip edits, masks/OCR, formats/fit/colors/CTA/SRT/narration, rendered preview, single/batch verified export, non-overwriting outputs, project save/open and dirty close/switch |
| Phụ đề · Dịch | Mandarin ASR, SRT parsing/trim/QC/preview, glossary/context, translation/cache/opt-in/quota errors, optional review and SAPI/Piper narration |
| Affiliate | Products/campaigns/links, manual metrics, paged library, validated CSV aggregation and accurate report provenance |
| Lên lịch | Connected channels and provider schemas, upload, explicit scheduling approval, receipts, persistent deduplication and uncertain remote-result handling |
| Cài đặt | Existing paths/preferences/secrets, themes, resource limits, privacy scrub actions, model/tool diagnostics and redacted log export |
| Hàng đợi batch | CSV/JSON manifests, local jobs/deduplication/retry/interrupted recovery, status filters/pagination/counts/cancellation/provenance |
| Kiểm tra video | Codec/resolution and actual display SAR/rotation/aspect, credit/CTA/platform guidance; raw metadata remains available |

## Verification and cutover gates

1. Record the original twice, resolve unstable outputs explicitly, preserve original cases and tests. Record exceptions/messages as well as valid results wherever applicable. Do not add tolerances, known differences or waivers without the user's item-specific decision.
2. Each unit: rules → bridge → recording → faithful Rust implementation → build/diff/gate → benchmark → fresh review. Benchmark results are evidence, never an automatic claim that Rust is faster.
3. A Rust front door may temporarily call the original while migration is in progress. Keep that fallback visible and measured; the final application cannot depend on original Python application modules.
4. CLI replay and 922 baseline blockers are distinct from the 262 Python tests. Port the behavior those tests cover; do not claim that original tests passing proves a Rust implementation equivalent.
5. Desktop acceptance: 9 populated pages × 2 themes × 3 sizes, Windows 100%/125%/150% DPI, 12 clips, real audio/video, dialogs/drop/Unicode paths, forced A-after-B results, editing during save, cancellation/partial success, active-task close and paging under delayed I/O.
6. Data/API fixtures: real existing DB/project/settings and exact serialized identity fixtures; network errors/quota/ambiguous publish statuses; secure secret migration and redaction. Use isolated test data rather than modifying real user records or submitting real posts.
7. Package Windows portable with native engines, fonts, models and notices, run all self-tests without installed Python/checkout/PATH dependencies, publish ZIP/checksum as CI artifacts.
8. Complete every recorded unit and app case, no original-app fallback, zero unclosed obligations, fresh review and successful `app lift`. Do not merge an incomplete rewrite into `main`.

## Checkpoint and decision index

[DECISIONS.md](DECISIONS.md) distinguishes explicit user requirements from proposed technical choices. [GLOSSARY.md](GLOSSARY.md) standardizes domain names. [HANDOFF.md](HANDOFF.md) records this checkpoint and the next permitted action.

User approved existing external engines, egui and autonomous execution of every wave through the decision cards. No equivalence-bar relaxation, waiver, attestation or hand binding was approved. Unexpected behavior differences remain blockers until resolved.

## Active isolated desktop spike claim

- Claimed by `/root/research_rust_desktop` on 2026-12-10 UTC: embedded egui audio/video playback feasibility. Owned paths: `rust/desktop-spike/` only. Cases: actual moving frames with synchronized audio, play/pause, seek, duration, source switch and close/cancel; build and deterministic subprocess/player tests locally, Windows native acceptance explicitly pending. This is a spike, not completion of the desktop wave. `rust/core/` and `rust/app/` are outside this claim.

- Desktop spike local checkpoint by `/root/research_rust_desktop`, 2026-12-10 08:38 UTC: 3 unit + 2 real-media integration tests, clippy and native X11/Mesa window smoke passed; explicit null audio sink only. See `desktop-spike/EVIDENCE.md`. Windows/hardware audio acceptance remains open.
- Claimed by `/root/research_rust_desktop`, 2026-12-10 08:39 UTC: `rust/desktop/` native egui application library, all nine existing pages and actions, runtime worker dispatch, data/project compatibility and full editor state. May extend playback adapter under `rust/desktop-spike/` for shared volume/control support; no edits to `rust/app/`, Python or other agents' crates. Cases to close: populated pages/theme/DPI, source/report/queue async pages, real playback/IN-OUT, per-clip edits/masks/CTA/subtitle/narration, project dirty save/switch/close, model/download/publish workflows and preferences/secrets. This claim does not mark those obligations complete.

## Active domain port claim

- Claimed by `/root/port_domain` on 2026-12-10 UTC: `rust/domain/`, `rust/affiliate-metrics-rs/src/port.rs`, and supplementary original-input fixtures under `rust/reference/metrics-inputs.jsonl`. First cases: Metrics constructor/error messages, integer/float/bool arithmetic, finite validation, zero denominators and Python rounding. Then reports, glossary/CTA validation, SRT/QC and shared DTOs. Original application sources and generated bridge wrappers are outside this claim. Gate/review evidence will be recorded before any unit is marked complete.

## Active storage implementation claim

- Claimed by `/root/research_rust_contracts` on 2026-12-10 UTC: complete native data/storage primitives. Owned paths: `rust/storage/`, `rust/reference/storage_*`, optional generated `rust/storage-*-rs/`. Cases: old schema opens without loss; every Store operation/transaction and owner lease; Python-compatible submission keys; assets/hash/atomic publication; project snapshots and JSON; OS secret/settings migration. Existing Python files and other Rust crates remain outside this claim. Native Windows keychain acceptance remains pending until tested.

## Active media/models/download implementation claim

- Claimed by `/root/research_rust_media` on 2026-12-10 UTC: owned paths `rust/media/`, `rust/reference/media*`, and `rust/media-*-rs/` only. Cases: faithful geometry/SAR/rotation/filter argv, masks/CTA/SRT/narration, source protection/non-overwriting exports/cancellation, pinned OCR models, native ASR/SAPI/Piper and existing external F2/yt-dlp protocol. No original Python source or other crate edits. Implementation is not marked complete without actual differential/real-engine evidence; inference/runtime blockers remain explicit.

## Active integrations implementation claim

- Claimed by `/root/port_integrations` on 2026-12-10 UTC: `rust/integrations/`, `rust/reference/integrations_*`, and optional `rust/integrations-*-rs/`. Scope: native Postiz HTTP/caching/schema selection, immutable publishing requests and durable orchestration through a storage trait, Gemini translation/review/cache. Cases: auth/path/upload payloads, receipt uncertainty/partial evidence, bounded concurrency, canonical identity, no automatic resend, explicit Free Tier and exact prompts/cache. Existing Python and other Rust crates are outside the claim. Real accounts are never called by tests.

### Claim: /root — runtime / batch / front door
Paths: `rust/runtime/`, `rust/batch/`, `rust/app/`, `rust/app-cases/`, `rust/reference/cli-*` and runtime/batch oracle helpers. Cases: bounded subprocess I/O and process-tree cancellation, resource isolation/tasks/late results, log redaction, original CLI flags, manifest and queue recovery. Started 2026-12-10 UTC; in progress, no gate claim.

### Claim: /root/review_metrics — separate upstream codec repair
Paths: `/workspace/scratch/rust-anything-codec-fix/` only, with a repeatable review probe under `/tmp/review_metrics_probe.py`. Scope: distinguish ordinary reserved-key Python dictionaries from transport markers in both recording codec and generated PyO3 conversion; narrow tests. No application implementation changes or generated glue edits. Tool patch must receive fresh independent review before install/regeneration. Started 2026-12-10 UTC.

### Claim: /root — logging comparison boundary
Paths `rust/runtime-redact-rs/`, `rust/reference/runtime-redact-inputs.jsonl`. Return-only recording covers redaction; log filesystem effects stay explicit native/app tests, not stubbed returns.

## Active ASR implementation claim

- Claimed by `/root/research_rust_contracts` on 2026-12-10 UTC after storage evidence preparation: native FasterWhisper orchestration. Owned paths: `rust/media/src/models/asr.rs`, `rust/media/ASR_STATUS.md` only; Cargo/model module registration belongs to `/root/research_rust_media`. Cases: Mandarin default beam-5, Silero VAD chunking/restored timestamps, feature extraction, fallback/no-speech/prompt state, cancellation/no partial SRT, CPU int8/CUDA float16. Native model inference and Windows deployment remain unverified until actual model/runtime builds run.

### Storage checkpoint (2026-12-10 UTC)

`douyin_storage` now implements every Store SQL operation, legacy column migrations, owner leases, source/product/cache/publication/receipt pages, atomic text/hash/immutable assets, project documents/revisions and preference/credential compatibility adapters. Native checks: 13 tests passed (12 contracts plus one differential test comparing ten isolated original Store scenarios), clippy with warnings denied passed. The serializer comparison adapter `rust/storage-identity-rs` passed exact 224/224 and gate; held-out generated no new cases. No tolerance, waiver or known difference was accepted. This is serializer evidence plus explicit Store fixtures, **not a claim that all stateful Store/GUI behavior has a rust-anything unit gate**. Fresh review and native Windows keychain/settings acceptance remain open. Evidence: `rust/storage/evidence/`; API/status: `rust/storage/README.md`.


## Integrations checkpoint

- `/root/port_integrations`: native crate `rust/integrations/` implemented; 13 native integration tests and clippy with warnings denied pass. Temporary comparison bridge `rust/integrations-contract-rs/` passes gate with **51/51 exact** cases, messages enabled, no dropped cases/tolerance/accepted differences; see [evidence](integrations/evidence/gate.json) and [API/limits](integrations/README.md). Original URL/receipt/Qt form/Gemini orchestration is invoked by the transparent oracle; reported source coverage is only that adapter. Fresh independent review and full-app wiring/Windows acceptance remain pending. Do not mark the whole integrations/application wave complete from this checkpoint.
- The caught synthetic dispatch error in the oracle was refactored to an equivalent direct error DTO; all 51 old/new recording entries are identical, and the original application business source was not changed. No waiver or verdict relaxation was used.

- `/root/port_domain` claim extension (2026-12-10 UTC): `rust/domain-rs/`, `rust/reference/domain_oracle.py`, `rust/reference/domain-inputs.jsonl` for recorded original behavior of native domain operations. Adapter comparison does not close original GUI/class obligations by itself.

### Domain checkpoint released for integration / review

`/root/port_domain` has completed its implementation checkpoint and released the claimed paths for root integration and independent review. See `rust/domain/HANDOFF.md`: native library 25 tests, 927 fresh comparisons, Metrics recorded gate 331/331 and domain recorded gate 1141/1141, all exact without loosened comparison. The independent Metrics probe's one frozenset marshalling mismatch remains open; original class/GUI/OS obligations are not marked done. No app files were edited. Fresh reports/SRT review remains a root acceptance step.

### Reviewed domain product fixes

The later independent review found a decimal exponent panic, CSV double-BOM overconsumption, CR-only SRT file handling and Unicode error-repr differences. `/root/port_domain` fixed these, preserving valid constructor extremes and exact original errors; the independent reviewer replayed all reported findings with zero remaining differences. Updated checkpoint: **31 native tests, 1,014 fresh comparisons, Metrics 331/331, domain 1,228/1,228**, exact and unloosened. The previous 1,141 cases are preserved as provenance. Root additionally approved exactly three desktop SRT file-reader calls and one Gemini call to use the shared file-text parser; real-file and mocked-translation regressions passed, together with all **16 integration contracts**. Original Python application sources and fixtures remain unchanged. Whole-app and nonproduct Python-binding obligations remain separately tracked.

### ASR evidence tooling claim extension

Root additionally requested a runnable native binary/original comparison for CI model acceptance. `/root/research_rust_contracts` owns `rust/media/src/bin/asr_oracle.rs` and `rust/reference/asr_parity.py`, plus an optional synthesized-speech fixture generator `rust/reference/asr_audio_fixture.py`. No other agent's Cargo/model module files are edited. The comparison must preserve exact SRT bytes, detect an unstable original by two runs, and must not substitute canned transcript answers.

## Independent runtime / batch review claim

- `/root/port_integrations` performs fresh review against the original runtime/process/batch code. Approved additional owned path: `rust/batch/tests/` only for original-computed golden fixtures and regressions (no batch/runtime implementation edits). Findings/probes are returned to `/root` for fixes; integration implementation ownership remains unchanged.

## Narrow batch parser fix claim

- `/root/port_integrations`, 2026-12-11 UTC, authorized by `/root`: implementation ownership of `number()` only in `rust/batch/src/lib.rs`, its direct `douyin_domain` dependency declaration if needed, and existing `rust/batch/tests/`. Correct the three original-computed normalization failures while preserving rejection of nonblank C0-wrapped numeric text. No other runtime/batch implementation edits.

## Native entry integration claim

- `/root/native_entry`, 2026-12-11 UTC, delegated by `/root`: owns `rust/app/` only. Cases: original CLI flag parsing/priority/version/help/errors, native dependency/render/OCR/UI checks and default egui launch. Wire the ROOT command only after a gated comparison crate is available; keep generated fallback and kill switch until full-app lift. Product `native-models` includes OCR and ASR; model-free builds are development builds. No original sources/cases or other implementation crates are edited.

### ASR CI claim extension (2026-12-11 UTC)

Root assigned `/root/research_rust_contracts` ownership of `.github/workflows/rust-asr-parity.yml`: Linux native build, separately pinned compatible Python reference, immutable official Hub model retrieval, generated Mandarin/silence corpus, two-run original stability and exact native SRT/VAD comparison, bounded failure annotations and preserved evidence. No push or paid/live service action is part of this claim.

## Active media parity CI claim

- Claimed by `/root/research_rust_media` on 2026-12-11 UTC at root's explicit request: `.github/workflows/rust-ocr-parity.yml` and `rust/media/ci/`. Reproduce native OpenCV 5.1.0 + IPP 2026.1.0 and pinned RapidOCR/ONNX Runtime reference, verify immutable corpus against the original twice and the Rust pipeline, publish exact reports and component hashes. This is OCR/media evidence only, not whole-application completion.

- Additional claim by `/root/research_rust_desktop`, 2026-12-11 UTC, explicitly delegated by root: corrective LLVM/bindgen setup in `.github/workflows/rust-parity.yml` for the observed Linux miniaudio opaque-struct failure. Preserve all existing jobs/checks; no push from this agent.

### Native entry checkpoint

- `/root/native_entry`, 2026-12-11 UTC: `rust/app/` now has native CLI orchestration and ROOT dispatch generated by `app wire` after the domain adapter's normal exact 1141-case gate. Native debug build/check, three CLI tests, clippy with warnings denied and 67 further original CLI probes pass. App replay is **4/4 exact, zero original fallback** for its four CLI cases. Real native render smoke passed; generated original/unit kill switches remain and were verified. [Entry evidence](app/EVIDENCE.md). Product `native-models` forwards both OCR/ASR features; model-free release builds are rejected. This does not close GUI/model/Windows/registry/lift obligations and does not constitute final cutover.

## Native F2 worker claim

- `/root/native_entry`, 2026-12-11 UTC, explicitly assigned by `/root`: owns new `rust/f2-worker/` only. Port the application-owned `scripts/f2_worker.py` validation, mode/argument mapping, bounded result manifest and atomic fsync publication into native Rust `DouyinF2Worker`; separately packaged upstream `F2Engine` remains an approved external provider. Child inherits the worker's process group and stdout/stderr so native app cancellation reaches both. Evidence: fake offline provider, unchanged Python write_results oracle and URL/error fixtures; no live service calls or original Python changes.


## Final integrations / publication-boundary checkpoint

- Native integration suite now passes 15 tests, including eight original-computed request/ledger characterizations. The comparison bridge passes **59/59 exact** cases with messages and no relaxed flags; all earlier 51 answers remain unchanged. Numeric targets cannot be dropped from expected receipt coverage, unhashable IDs fail before upload, and bool/integer identity semantics match the original. Asset cancellation and I/O retain their receipt classifications. Fresh code inspection verified the desktop uses the classifier, displays actual target/settings review data and prevents overlapping channel loads. See integration evidence/API documentation. Complete-app/Windows acceptance remains a separate gate.
- Authorized batch parser fix and independent review regressions: **7 native batch tests pass**, including 30 original-computed normalization subcases and a real FFmpeg retry/cancel/orphan/source-integrity workflow; all old fixture rows and original job preimage were retained. Runtime's **7 tests and independent UTF-8/partial-output/cleanup probes pass**.

### Media acceptance checkpoint (2026-12-11 UTC)

- `/root/research_rust_media`: normal `rust-anything gate rust/media-contract-rs --json` passed all checks and **261/261 exact**, including generated malformed-input errors, with 100% adapter line coverage, exact messages/key order and zero known/tolerated/dropped cases. Fresh independent review/app wiring remain coordinator work. Original recordings/source hashes were preserved; only generated config root metadata was rebased to the actual application root and normally rerecorded before porting.
- Native OCR comparison helper passed **10/10** with two stable unchanged original runs, exact model/version/runtime hashes, boxes/text/confidence; native acceptance separately verifies masks and repeated inference. Matching OpenCV5.1.0+IPP2026.1.0 fixed the observed4.10 crop/confidence mismatch. See `media/STATUS.md`, `.github/workflows/rust-ocr-parity.yml` and `media/ci/` for repeatability. No whole-app/Windows/Whisper acceptance claim.
- `media/WINDOWS_BUNDLE.md` records CPU build, OpenCV linked-DLL placement, shared ORT discovery, separate CUDA requirement, pinned model hashes and notice inventory. Exact RapidOCR3.10.0 wheel model notice+Apache license are preserved with provenance under `media/licenses/rapidocr-3.10.0/`; that notice explicitly covers the three pinned models. Reference-only DejaVu fixture retains its full font license and does not alter application font selection.

## Independent native contract review claim

- `/root/review_native_contracts`, 2026-12-11 UTC, explicitly delegated by root: owns `rust/research/native-contract-review.md` and review-only evidence for fresh reports/subtitles/numeric text/CLI comparison against unchanged Python originals. No implementation or recorded-case edits. Extended scope: independent media/integrations review of source protection, receipt state and model input validation; findings go to owners before fixes. This review does not close Windows/GUI/model acceptance.

## Native Windows packaging claim

- `/root/native_entry`, 2026-12-11 UTC, explicitly assigned by `/root`: owns new `rust/packaging/build_windows.ps1`, minimal upstream-only `rust/packaging/f2_provider_entry.py`, supporting packaging documentation and `.github/workflows/rust-windows-build.yml`. Build real release/native-models app and Rust F2 worker, freeze only approved upstream F2 into its peer engine; stage pinned media/model/runtime/font assets and notices, verify clean extracted ZIP self-tests without installed Python/PATH tools, inventory every component and hash ZIP. Existing Python workflow remains intact. Windows execution/voice/hardware acceptance is not claimed before actual runner evidence.

### Project and asset compatibility comparison claim

- `/root/research_rust_contracts`, 2026-12-11 UTC, extending root's storage ownership: `rust/reference/storage_project_oracle.py`, `rust/reference/storage_project_inputs.jsonl`, `rust/reference/storage_assets_oracle.py`, `rust/storage-project-rs/`, storage conversion fixtures/tests and `rust/reference/asr_feature_compare.py`. Transparent adapters exercise unchanged original conversion/validation, retain all errors/messages/key order, and do not close whole-project/media/OS acceptance on their own. Asset test rebases only recorded process-working-directory prefixes for relative paths; no business field is normalized away.

- Integrations owner follow-up (2026-12-11): claimed `rust/integrations/`, `rust/reference/integrations*` and integration bridge evidence for accepted-receipt persistence failure. Preserve remote IDs on transient accepted-write failure, retain owner fencing, add unchanged-original computed regressions. No publishing or original Python business-source edits.

- Integrations receipt durability follow-up complete (2026-12-11): accepted persistence participates in error handling; unknown fallback preserves remote IDs/posts/media and the original owner fence. Four expectations execute unchanged original `submit_request` with controlled store faults. Native 17/17 tests and all-target clippy pass; exact rust-anything gate 63/63 passes, every previous 59 decoded entry identical, no dropped cases/tolerances/accepted differences. Evidence is under `rust/integrations/evidence/`; this bounded adapter gate is not whole-application parity or live Postiz acceptance.

- 2026-12-11 desktop checkpoint: native nine-page controller, 23 tests and clippy passed; standalone playback 4+2 tests/clippy passed after cancellable shared probe API; final styled 54/54 captures at logical1.5; source frozen for combined checkpoint. Windows audible/model/portable acceptance remains gated. Evidence: rust/desktop/EVIDENCE.md.

### CTA cache preservation checkpoint

- `/root/research_rust_media`, after `412c81f`: preserved original `layout_cta`'s thread-safe **256-entry LRU** and `font_path`'s successful-path memoization, while retaining explicit font overrides and owned result isolation. Original cache had been omitted: warm261-case Rust cost fell from5.26ms to19–22µs (original26.6µs), measured bridge-inclusive. No glyph/metric/fitting algorithm changed. A separately reproduced U+001C–U+001F blank/word-separator mismatch now uses the domain Python whitespace helper.
- Exact gate **261/261** passes after final source change;8 unit tests, unchanged244 fixtures,4 integration tests including realFFmpeg, fresh platform font comparison **144/144** and nativeOCR+ASR all-target clippy `-Dwarnings` pass. Reports and before/after measurements: `media/evidence/cta-cache/`. No recordings or original source were edited; no model rebuild, commit or push by this agent.

- Independent layout-cache review closed after reproducing/fixing corrupt first font fallback (actual FT load+18px sizing before default-path memoization). Public checks:96 exact separator/canvas cases, LRU/error/clone probes and3200 calls across8 threads. Final reviewed benchmark original27.56µs/Rust19.66µs=1.40x; exact261 gate and native all-target clippy rerun passed.

### Controlled ASR frontend evidence extension (2026-12-11 UTC)

- `/root/research_rust_contracts`, explicitly requested by root after the real Tiny SRT mismatch: owns `rust/reference/asr_feature_stages.py` and `rust/reference/asr-evidence/`. The probe retains the unchanged original FFT, varies native arithmetic stages, records exact bit counts/package/input/source hashes, and never runs in the product. Diagnostic outcomes do not waive SRT differences or change baseline versions. Preserve the current model runner before pushing these ASR-filtered paths.

## Native developer helpers claim

- `/root/port_domain`, 2026-12-11 UTC, explicitly assigned by `/root`: owns new `rust/devtools/` only. Replace application-owned `scripts/benchmark_history_discovery.py`, `benchmark_overlay_queries.py`, `benchmark_task_resources.py`, and generic CI check-wrapper behavior with scratch-only native Rust executables. Retain `--output-dir`, measured workload/result keys and functional workloads; identify Rust/OS memory and native event-loop measurements honestly instead of claiming Python tracemalloc/Qt timings. Use native storage/runtime/integrations/media APIs, real offline mock transport, genuine child output, and measured files/queries; no canned results, network services, Python-original edits, main build edits or heavy model feature targets. Parent coordinates independent review before cutover.

- 2026-12-11 desktop benchmark-support claim/checkpoint: own rust/desktop/src/benchmark_support.rs plus feature-only controller hook and shared rows helper. API project/receipts runs real EditorModel/Runtime/egui ticks and isolated storage; 24 feature tests and clippy passed. Windows DX12 backend explicitly enabled for both desktop manifests; target-Windows feature trees recorded, no renderer fallback.

### Native developer helpers checkpoint — 2026-12-12 UTC

- `/root/port_domain`: `rust/devtools/` contains four native developer binaries with original benchmark workload/result schemas and optional `--output-dir`. All three complete native workloads run with empty `PATH`/no `PYTHONPATH`, actual Store/Postiz/cache/FreeType/Runtime/egui APIs, isolated retained scratch files and measured results. Existing unrelated databases/downloads remain unchanged; retained saved 500-clip project and its output folder are verified inside scratch.
- Final checks: fmt; all-target clippy with warnings denied; **7 functional contracts passed, 0 failed/ignored**; locked target-Windows metadata resolves. Two unchanged-original runs and a final measured Linux debug native run plus saved project, actual cargo logs and source hashes are retained under `devtools/evidence/`. Method metadata explicitly distinguishes native RSS/egui/debug measurements from Python tracemalloc/Qt; no canned values, original-source edits, relaxed gate settings or whole-app completion claim. Source is frozen for coordinator review/combined checkpoint. See `devtools/EVIDENCE.md`.

### Native CTranslate2 4.9.1 bridge claim (2026-12-12 UTC)

- `/root/research_rust_contracts`, explicitly assigned by root after identical-tensor CI still differed: owns new `rust/ct2-engine/` (Rust C ABI client, native marshalling shim, isolated preparation builder, pinned public headers/notices/provenance), plus existing ASR integration paths. The Windows shim is a separate /MD DLL; application/OpenCV /MT remain separate. Only primitive buffers and owned registry handles cross the C ABI; transcription/VAD/frontend/fallback/timestamps/cache/cancellation remain Rust. Exact official4.9.1 native engines and public headers are pinned. Integer prompts must remove duplicate-ID string aliasing; no private-pointer hacks, CRT mismatch suppression, tolerance or original-version change. Coordinate shared Cargo/packaging edits with root before changing dependencies.

- Root, Dec12: extracted unchanged pure text redaction into `rust/redaction`; runtime public API remains a re-export. The exact239-case bridge no longer depends on unrelated process management, which the static gate correctly forbids for a text port. Independent review verified body/pattern/API/locking identity and untouched cases. Fresh normal gate239/239, runtime1+7 tests and clippy pass; no verdict flags or recordings changed.

### Isolated native ASR feature mathematics claim (2026-12-12 UTC)

- `/root/research_rust_media`, explicitly assigned by root: owns NEW `rust/asr-math/` only. Implement/probe pure native NumPy-compatible complex absolute, pinned native OpenBLAS matrix multiplication and CPU-dispatched SVML/scalar logarithm; preserve source/license/provenance and compare all four authored audio tensors bit-for-bit with unchanged original. Do not change media ASR, other Cargo manifests or PowerShell; integration follows the separate exact-engine/original-tensor proof.

### Independent ASR math acceptance claim — 2026-12-12 UTC

- `/root/port_domain`, explicitly assigned by `/root` and coordinated with media owner: owns `rust/asr-math/ci/independent_cases.py` and review-only `independent-review*` evidence/documentation. Consolidate the unchanged fresh 55 normalized-S16/config inputs and 12 boundary/config inputs into migration-only exact paired tensor/error checks against two original FasterWhisper/NumPy runs, including the two zero-frame cases previously recorded without a native pair. Fail closed on stale artifacts, child errors and inconsistent output/status. No library, native model, original-source or production-media edits.

- 2026-12-12 native_entry claim: owns `rust/asr-math/tools/`, Windows `ASSETS.json` profile and its full wheel-license text, plus packaging math staging/default-extraction proof. Coordinates loader/media runtime schema with research_rust_contracts; leaves math algorithms/profiles and original Python unchanged. Linux checked builder smoke, two extraction/cache-integrity tests and clippy pass. Actual pinned Windows wheel DLL imports/exports/digests inspected and PowerShell staging/tamper probes pass; Windows runtime/tensor acceptance remains pending CI.

### Independent ASR math review checkpoint — 2026-12-12 UTC

- `/root/port_domain`: found/proved singleton SGEMM-vs-GEMV/DOT rounding differences, pure-config/error differences, and a stale kernel-report false pass; media owner repaired each. Reviewer authored migration-only `asr-math/ci/independent_cases.py` retaining the exact previous 55+12 inputs, pairing the two previously unpaired zero-frame errors, and appending three explicit NaN/±Inf cases without payload normalization. **70/70 paired cases pass: 64 exact tensor cases, 6 exact errors**, two stable original runs each; raw filters/Hann exact where constructor succeeds. Existing67 input hashes/results independently verified unchanged. Fresh bad-child, missing-binary, stale-output and wrong-pin tests fail closed.
- Final bounded review, source/binary hashes and independent positive/negative evidence are under `asr-math/independent-review.md` and `asr-math/evidence/independent-review*`. Driver SHA fa5e190a5cfdf6982c4437fe4a4911a351cb967c76a9cbb8de4180f9867dc2b4; math source f3004c915a3cf5b43ca714ad5d483e7006d7b88355e71093f80df4e09d519512. No production-media or original-source edits by reviewer; tracked driver/evidence frozen. This is Linux pinned-asset math acceptance, not Windows/inference/SRT/whole-app acceptance.

### Read-only cutover entrypoint audit claim — 2026-12-12 UTC

- `/root/port_domain`, explicitly assigned by `/root`: owns review-only `rust/research/cutover-entrypoints.md`. Inspect original/default launch/install/build/developer helpers, production/native workflow triggers and release routes, current docs and native app CLI/version/fallback state. List precise deferred Rust cutover tasks after actual native ZIP and complete migration acceptance, with rollback considerations. No launcher, workflow, library, original-source, registry waiver/binding or production edits.

### Bridge application-root ownership metadata claim — 2026-12-12 UTC

- `/root/port_domain`, explicitly assigned by `/root` and coordinated with `/root/review_native_contracts`: owns metadata conversion for `rust/domain-rs/`, `rust/storage-identity-rs/`, `rust/storage-project-rs/`, `rust/integrations-contract-rs/` only. Full immutable pre-change crate/original-file backup is outside the repository at `/workspace/scratch/bridge-ownership-backup-20261212T155815Z`. Preserve every canonical original file, all port logic and all 1228/224/53/63 ordered inputs/decoded results/post-state; normal refresh and count0/messages recordings twice, then normal build/bench/gate. Stop/restore on any changed input/result. No original code, app entry, decisions, bindings, waivers or known-diffs edits. This corrects source ownership/inventory only and does not close 604 exports.

- Bridge metadata evidence extension (same ownership claim): review-only `rust/research/bridge-ownership-metadata.md` and `rust/research/bridge-ownership-evidence/` retain backup/file-map/hash proof, two unchanged recordings per bridge and fresh normal gate/benchmark captures. No case answers, input order/multiplicity or port logic are changed by this documentation.

### Bridge ownership metadata checkpoint — 2026-12-12 UTC

- Four bridges now have application-root metadata (`../..`) with `rust/reference/` unit/export paths; every canonical original file/source hash is preserved. Full pre-change backups remain outside repo. Two normal count0/messages recordings per bridge preserve **all case bytes**, ordered inputs/duplicates, decoded types/float bits/answers/post-state and 1228/224/53/63 counts. All `port.rs` sources unchanged; generated changes come only from normal reviewed-tool refresh. No originals, application entry, decisions, bindings, waivers or known-diffs edited.
- Fresh normal build/bench/gate pass all four exact case sets, messages/order preserved, zero tolerance/known/dropped/unchecked cases. Domain held-out44fresh+50perturbed pass; other3explicitlynothingnew. All7units now meet canonical-root inventory inclusion, with331/1228/224/53/261/63/239 cases unchanged; no reduction/closure claim for604original exports. Independent metadata/backups/generatedcodec peer review PASS. Evidence/report: `research/bridge-ownership-metadata.md`, `research/bridge-ownership-evidence/`; peer JSON under `research/unit-execution-reach/ownership-peer-review.json`. No commits or push by this agent.

### Direct glossary bridge feasibility claim — 2026-12-12 UTC

- `/root/port_domain`, explicitly assigned by `/root`: isolated scratch experiment under `/workspace/scratch/glossary-direct-experiment/`, original application root and unchanged `src/douyinhehe/glossary.py`, no existing bridge/case edits. Inspect Path-return/stateful/default data behavior and normal recorder/gate limitations before attempting a direct scaffold port using existing domain/storage services. Only scratch user-data may be read/written. If filesystem/error/Path fidelity cannot be proven through normal supported recording/gates, preserve the blocker outside the main app; no forced checks, manual obligation mapping, waived behavior or push.

- Direct glossary feasibility evidence extension (same ownership claim): review-only `rust/research/glossary-direct-feasibility.md` and `rust/research/glossary-direct-evidence/` preserve the exact failing normal gate/diff, input-only corpus, unchanged original recordings/hash proof and two-run production error/persistence repro. Experimental bridge remains outside the repository/app; no original or native production source changed. Proposed follow-up fixes require parent coordination while Windows builds run.

### Glossary JSON diagnostics investigation claim — 2026-12-12 UTC

- `/root/port_domain`, explicitly assigned by `/root`: owns review-only `rust/research/glossary-json-diagnostics.md` and `rust/research/glossary-json-evidence/`. Inspect unchanged original JSON decoding versus current native glossary, create fresh twice-original actual-file corpus and source-level parser/options analysis in isolated `/workspace/scratch/glossary-json-research/`. Preserve all existing originals/bridges/cases/production source. Any demonstrated narrow prefix-rule proposal remains scratch-only, with broader JSON/value-model differences explicitly open; no registry closure, waiver, forced gate or push.
