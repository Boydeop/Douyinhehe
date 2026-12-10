# Douyinhehe: whole-application Rust migration

Status: planning checkpoint; **no application code has been ported yet**.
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

## Proposed architecture (awaiting approval)

One Cargo workspace under `rust/`, a reusable core and a native desktop application. Use `eframe/egui` for Rust UI code, typed application state/actions and immutable job inputs, a bounded background runtime with typed completion messages, and a separate media playback adapter. Preserve native file dialogs, Vietnamese/Chinese text, keyboard shortcuts, both themes and all nine feature pages.

Keep FFmpeg/FFprobe as native bundled engines. Prove synchronized playback/audio/seek/close on Windows before committing to the GUI backend. Do not substitute still frames or shelling out to an external video-player window for embedded playback. GUI spike failure blocks that architecture choice.

Use SQLite-compatible storage (`rusqlite`), HTTP (`reqwest`), explicit Python-compatible serialized identities and Decimal semantics, OS credential interoperability and the same local project/manifest/SRT/receipt formats. Research citations and limitations are in [research](research/).

## Complete migration waves

| Wave | Existing modules / capability | Rust target and required evidence | Status |
|---|---|---|---|
| 0 | `affiliate.py`; core value/error semantics | First bridge: `Metrics` / `as_dict`, temporary `--end-state scaffold`. Record generated and existing-test inputs, valid/invalid counters, zero division, non-finite commission, exact Python rounding and Unicode/error behavior. Pass diff, gate, benchmark and fresh review before claiming completion. | Proposed first unit; not claimed or bridged |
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

Pending user decisions: external download-engine policy; Rust GUI choice with tested playback gate; approval of this plan/first unit and temporary scaffold end state; whether approved waves may proceed autonomously with progress reports rather than approval after every unit. No equivalence-bar relaxation is proposed.
