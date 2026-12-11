# Douyinhehe: whole-application Rust migration

Status: plan approved; first unit and desktop playback proof in progress.
Reference: `80ede5664f4b3b0d37368019853272dd572626df` on `main`.
Working branch: `rewrite/rust-feature-parity`.

## Goal and acceptance contract

Rewrite all application logic and desktop workflows in Rust while retaining every existing feature. Keep the Python implementation runnable as the behavior oracle until the replacement passes the cutover gates. No placeholder pages, static-image replacement for video playback, silently dropped optional features, weakened tests, accepted mismatches or unverified claims of parity.

The user has already specified the complete feature scope. No question about dropping features is needed. Whether Python-containing third-party download engines are acceptable remains an explicit architecture decision; see [DECISIONS.md](DECISIONS.md).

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
| 0 | `affiliate.py`; core value/error semantics | First bridge: `Metrics` / `as_dict`, temporary `--end-state scaffold`. Record generated and existing-test inputs, valid/invalid counters, zero division, non-finite commission, exact Python rounding and Unicode/error behavior. Pass diff, gate, benchmark and fresh review before claiming completion. | Claimed by /root; paths rust/affiliate-metrics-rs; cases: counters, validation, rounding, zero denominators; started 2026-12-10 UTC |
| 1 | `affiliate_reports`, `glossary`, `cta_presets`, subtitle value/parser/QC rules, `video_geometry`, `overlay_layout` | Deterministic domain modules; Unicode code points, ordered outputs, two distinct monetary rounding policies, SAR/rotation and measured full-text CTA fit. Preserve errors and limits, not just happy paths. | Open |
| 2 | `core`, `credentials`, `file_ops`, `assets`, `projects`, `submissions`, `resources`, `logging_support`, `tasks`, `requests`, `processes` | Existing SQLite/settings/project/cache/secret compatibility; non-overwriting staged publish/rollback; content fingerprints and submission dedup identities; cancellation/partial success and current/saving/saved revisions. Keep duplicate remote-post prevention. | Open |
| 3 | `media`, `studio_engine`, remaining `editor_ops`, `batch`, `delivery`, `subtitle_qc` rendering | Real FFmpeg preview/export/masks/CTA/SRT/narration, common geometry, per-clip batch edits, manifest CSV/JSON, queue retry/recovery and provenance. Verify decoded pixels/audio/FFprobe output and source integrity. | Open |
| 4 | `publisher`, `postiz_contracts`, `channel_settings`, `subtitles` network/model paths, `tts_adapters`, `ocr_support`, `downloader`, `diagnostics`, F2 worker protocol | Postiz schemas/upload/schedule/receipts; Gemini Free Tier opt-in, bounded batches/cache/quota stops; CTranslate2-compatible ASR, bundled OCR preprocessing/inference/postprocessing; Windows SAPI and Piper; real download routing/fallback/diagnostics/updater. External-engine decision must be settled first. | Open; dependency decisions pending |
| 5 | `app`, `editor_workspace`, `studio_ui`, `table_models`, `async_tables`, `workers`, `ui_actions`, `ui_theme`, `theme`, `view_contracts`, all controllers | All nine populated desktop pages and complete embedded player; stateful editing/project/close behavior; modal save decisions; background paged tables; stale callback rejection; task/log panels; search/shortcuts/themes/DPI. New GUI tests must exercise behavior covered by the original Qt tests. | Open; UI/media architecture spike required |
| 6 | `__main__`, `__init__`, `launcher.py`, scripts, build/release workflows, bundled assets/licenses | Preserve CLI flags/self-tests/doctor, Windows portable build, offline OCR/render smoke, component inventory/checksum and a machine without installed Python. Port developer helper utilities and CI checks; preserve examples and docs. Unit gates, app replay, GUI evidence and obligations must all pass before lift/cutover. | Open |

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
