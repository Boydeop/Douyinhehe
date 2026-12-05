# Completion of the 5 December 2026 code and UI audit

Baseline: `f09a93eb218c19024725fb9ecc10081c282a2a15`. This document maps every finding and proposal in the supplied audit to its implementation. The linked HTML report was unavailable in this workspace; the pasted findings and acceptance criteria were used, with fresh Qt screenshots and reproductions.

## Data integrity and publishing

| Finding | Implementation and verification |
|---|---|
| P1: clip B overwrites clip A's voice | `AssetRef` records ID, SHA-256, version and path. TTS and translation stage a fresh file and atomically publish a unique filename, including when the hint is another clip's asset. Clip binding changes only after successful completion. Regressions cover sequential generations, reused paths and stale callbacks. |
| P1: queued job silently consumes changed video/SRT | Manifest jobs persist expected assets; workers verify them before and after rendering. Only validated staged output is published. Job-key v4 allows clean re-enqueue after changed legacy jobs; v3 records are migrated only when their original identity still matches. Both video and SRT mutation reproductions now fail explicitly for A while B succeeds. |
| P1: double scheduling sends duplicate requests | Controller disables and guards submission immediately. SQLite atomically deduplicates canonical content/schedule/channel requests across concurrent workers and restarts. Structured receipts retain submission/media/provider IDs. Owner-token leases fence live attempts. Timeouts remain unresolved until explicit Postiz reconciliation; no automatic resend. Mock HTTP tests cover double-click, concurrent clients, timeout/restart and confirmation. |
| P2: preview CTA differs from final export | Overlay typography/wrapping is composed once at the design resolution and uniformly resized for preview. Pixel comparison verifies the preview overlay is the exact scaled design. |
| P2: download erases research niche/score | Download registration preserves existing research metadata and applies suggested niches only to new sources. Regression preserves the original niche and score. |

## Performance

| Proposal | Implementation and verification |
|---|---|
| Batch holds render pool for 500 clips | Batch submits one clip per task at priority -10; interactive previews use priority 10 and can run between clips. One render worker remains the default. Queue-order regression verifies preview interleaving. |
| Avoid repeated full-file hashing | Bounded 2,048-entry SHA cache uses resolved path, device, inode, size, mtime and ctime. Identity is checked before/after hashing and at processing boundaries. Manifest/enqueue/run regression verifies one digest read for unchanged inputs. |
| Configure CPU threads and benchmark | Settings and `DOUYINHEHE_CPU_THREADS` allow 1 through the available CPU quota/affinity; FFmpeg and Whisper use the setting. Default remains at most two threads. Measurements below do not justify increasing render concurrency. |
| Bound SQL history reads and index queue status | History uses `LIMIT/OFFSET`; queue uses indexed status/id filtering with bounded pages. Query-plan regressions check indexes. |
| Large CSV callback stalls UI | Worker computes grouped results and summary; UI installs a table model and renders 50 rows per page without JSON serialization. A 5,000-group regression covers paging and summary. CSV ingestion still retains grouped results in memory. |

Synthetic benchmark on the four-CPU Cloud host (Python 3.12, FFmpeg 7.1.5): five seconds of 720×1280/30fps input, 360×640 preview with CTA and blur mask, three runs per setting. One thread: 0.8065/0.6812/0.6886 seconds (median **0.6886s**). Two threads: 0.7127/0.6998/0.9802 seconds (median **0.7127s**). These short synthetic results are host-specific and show no reliable benefit from extra parallelism. A 64MiB digest took 0.043512s initially and 0.000118/0.000038/0.000035s on valid cache hits; the initial file was already in the filesystem cache.

## Refactoring

| Proposal | Implementation |
|---|---|
| Explicit asset identity/version | `assets.py`; immutable generated assets are serialized into projects and verified before processing. |
| Typed controller/view interface | `WorkerView`/`DesktopView` Protocols, typed task contracts and project/asset DTOs; MyPy covers all 45 application modules. |
| Central task states | `TaskRecord` owns queued/running/succeeded/failed/cancelled, progress, resource and associated clip. Status and cancel buttons derive from active records. |
| Structured publication receipts | Durable `publishing_submissions`, media acknowledgement, provider IDs, ownership and explicit reconciliation UI. |
| History/queue table models | Shared paged Qt table model, bounded SQL fetches, status filter, stable-row updates and retry of the selected failed job. |
| One version source | Package metadata, window title and Windows build manifest read the canonical package version. |

## Interface and session safety

| Finding | Implementation and verification |
|---|---|
| Dark scroll regions have light backgrounds | Explicit canvas/content/viewport palette and stylesheet rules. Tests sample actual painted viewport pixels on all nine pages in both themes. |
| Studio clips controls at 1080×700 | Compact toolbar, shorter tab labels, wrapping form rows and separately scrolling inspector tabs. Tests check visible button text and reachability of reset controls. |
| Search chooses Studio for specific video queries | Ranked exact page labels and longer phrases, plus Vietnamese and `tts` aliases; six navigation regressions. |
| Status claims completion during other work | Aggregate task count/state independent of log messages; regression completes one task while another remains active. |
| Disabled export looks enabled | Explicit `#primaryAction:disabled`; rendered-pixel regression in both themes. |
| Scheduling requires JSON | Channel checkboxes, provider forms loaded from Postiz integration-settings schemas, and a readable review dialog. Advanced JSON remains optional. Missing schemas fail closed. Form regression covers required title/privacy settings. |
| Missing progress/cancellation | Task dialog and per-page cancellation; real byte progress for downloads, FFmpeg out-time progress and ASR segment progress. Owned subprocesses are terminated/reaped. Tests cover process-tree cancellation, ASR without partial output and cancelled real FFmpeg render without publication. Network requests and individual inference operations finish their current bounded operation before cancellation is observed. |
| Closing loses edits/work | Atomic save/open project, validation before applying loaded state, dirty prompt and cancellation/wait before closing active work. Project roundtrip, invalid asset and close regressions included. |

## Validation and review evidence

Local verification: **153 tests passed**, MyPy passed all **45 modules**, Ruff critical-error checks and `git diff --check` passed. Application self-test, Qt navigation smoke, real FFmpeg render self-test and bundled offline OCR inference passed. Qt screenshots were captured for all nine pages × two themes × three window sizes (54 combinations). Representative populated Studio views at 1080×700:

![Dark Studio at 1080×700](ui-audit-20261205/studio-dark-1080.png)

![Light Studio at 1080×700](ui-audit-20261205/studio-light-1080.png)

The PR workflow runs Linux and Windows Qt tests at scale factors 100%, 125% and 150%, with screenshot artifacts for each configuration. The separate Windows packaging workflow validates the portable application, FFmpeg, F2 and offline OCR. These automated/offscreen checks do not replace interactive Windows acceptance with installed voices or live Douyin, Gemini and Postiz accounts; those live services were not called for this change.

SQLite migrations are additive. Existing source research and render/publication history are preserved. Projects store absolute source/asset paths; moving source media requires a new import. Immutable outputs require a destination filesystem supporting hard links (local NTFS on Windows). A provider timeout cannot establish whether a post exists: unresolved requests deliberately require reconciliation.
