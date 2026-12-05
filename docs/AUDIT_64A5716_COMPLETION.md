# Follow-up audit completion: baseline 64a5716

This change addresses every finding and proposal in the supplied audit of `64a5716826be2b45ba418ca32c9afb9c07e1be6f`. The linked HTML report was unavailable in this workspace; the complete pasted findings were used, with fresh reproductions and Qt captures. The previous audit completion document remains a historical record.

## Correctness and integration findings

| Finding | Final behavior | Regression evidence |
|---|---|---|
| P1: Postiz create response reads `id` instead of `postId` | The adapter parses the official `postId`/`integration` array into typed provider-post DTOs. Acceptance requires exactly one unique post per requested integration. Receipts retain post-to-channel mappings. Malformed or incomplete HTTP 200 responses stay `unknown`, preserve available IDs/media, and cannot be resent without reconciliation. | Official OpenAPI example and schema copied into `tests/fixtures/postiz`, pinned to the documentation commit. Tests cover the exact documented response, multiple channels in reversed order, missing/duplicate/unexpected channels, duplicate/empty post IDs, malformed responses, persistence and deduplication. |
| P2: translation continues Gemini batches after cancellation | Check cancellation before each batch, after every API call, before review/cache, and before writing output. `CancelledError` crosses the adapter unchanged. An in-flight network request finishes its bounded operation; no further batch/review is started. | 33-caption tests cancel after the first translation, before review, and after review. They assert request counts, client cleanup and preservation of the existing SRT. |
| P2: export-all catches cancellation as failure/partial success | Export stops immediately at the cancellation boundary. Completed MP4s remain usable. `ExportResult`/`ExportFailure` and `TaskCancelled[ExportResult]` carry partial results; the worker task remains `cancelled`, with a retained-output count and open-output control. | Cancel the first or second clip; verify no following clip starts, no cancellation is converted to a clip error, and a real Qt worker displays retained output without a success/failure dialog. |
| P2: mask frame survives changed dimensions/fit | `FrameContext` captures clip, source time, dimensions, fit and both generation counters. A geometry change invalidates the frame and OCR callbacks, clears incompatible masks, blocks drawing on an empty canvas and asks the user to load a new frame. Restoring another clip's saved settings does not clear its masks. | Change portrait/crop to landscape/pad after drawing masks and starting OCR. Old frame/OCR callbacks are ignored; a new context is required. Fresh FFmpeg captures verify a landscape canvas is rebuilt. |
| P2: unresolved receipts disappear after 100 sends | Receipts use SQL-backed 50-row pages with a one-row sentinel, status filters including unresolved sending/unknown, and submission-ID prefix search. Sort order is stable; indexes cover status/date and date queries. | Insert 121 receipts, place the unresolved receipt older than 100 others, page to it, filter/search/select it, and verify empty searches. |
| Linux process-tree cancellation can hang on a SIGTERM-resistant descendant | Read stdout/stderr incrementally. Cleanup targets the owned Unix process group, escalates to SIGKILL even after the leader exits, and uses bounded waits/joins. No final unbounded `communicate()` remains. Windows retains `taskkill /T /F` with bounded waits. | Linux tests cover cancellation, timeout and an already-exited leader while a descendant ignores SIGTERM and holds inherited pipes. The existing cross-platform owned-process cancellation test remains. |

## Performance proposals and measurements

All measurements below are synthetic on the Cloud Linux host, Python 3.12. They establish resource behavior for these workloads, not a promised end-to-end speedup. Reproduce with `python scripts/benchmark_task_resources.py`; it uses temporary settings/data and mock HTTP only, and prints the result-file path.

| Proposal | Implementation | Measured result |
|---|---|---|
| Bound process output rather than accumulating `communicate()` | Two pipe readers retain at most 1MiB per stream. Callbacks receive fresh output tails; FFmpeg progress parsing preserves split lines. Returned process diagnostics are bounded tails. | For 8MiB stdout + 8MiB stderr, three runs: old capture peak Python allocations 33.60–33.63MB; bounded capture 5.53MB. Returned diagnostics fall from 16MiB to 2MiB. Polling added latency to this very short process: 0.102s median versus 0.028s for full capture. Memory is bounded independently of total emitted output. |
| Coalesce progress at 100–250ms and update changed rows | Worker reports are coalesced at 150ms, with a Qt timer flushing the latest pending report even if work waits. Final progress flushes at task completion. Progress updates one task row; aggregate status rebuilds only on state changes. Idle runners stop their timer. | A 10,000-report burst produced two progress signals in 0.0032s. Tests assert the final report, bounded signal count, no table reset, and delivery while the worker remains blocked. |
| Cache Postiz integration schemas | Bounded 128-entry, five-minute cache keyed by normalized server, hashed credential/account identity and integration ID. Cached schemas are copied before use. The user can explicitly reload schemas; errors are not cached. | Mock server with 2ms/request: 20 cold channels made 20 calls in 45.8ms; warm lookup made zero calls in 0.114ms; forced reload made 20 calls. Tests verify server/account/channel isolation, copies, TTL and force refresh. |
| Save project through a worker | The UI captures a detached snapshot. JSON serialization and atomic write/fsync execute in the worker. Only a successful save updates the saved baseline; later edits stay dirty. Open/save buttons guard overlapping saves. | 500-clip snapshot: median 2.15ms over five runs, 174,481 JSON bytes. With an injected 200ms slow-write delay, save submission took 6.07ms and the 10ms UI timer's largest gap was 13.23ms. The delay is a controlled simulation, not a disk benchmark. |

## Refactoring and interface proposals

| Proposal | Implementation / acceptance |
|---|---|
| Typed Postiz adapter contracts and official fixtures | `ProviderPost`, `ScheduleResult` and `ReceiptUncertain`, with OpenAPI-derived create-response fixtures and provenance. Other API operations retain their existing validation. |
| One cancellation boundary and typed partial exports | Queue, translation and editor propagate `CancelledError` to `Work`; typed partial exports are recorded separately from failure. |
| Shared `FrameContext` for canvas/OCR/callbacks | Geometry and clip lifetime are verified before callbacks apply results; no drawing on an invalidated image. |
| Generic task/result callback boundary | `Task[T]`, `Work[T]`, `JobRunner.submit(... on_done(T))` and `DesktopView.job` preserve result types, including `on_partial(T)`. A negative MyPy probe rejects an integer task wired to a string callback at both interfaces. |
| Separate close states and remember Save/Discard | `ClosePhase` separates idle, awaiting-save, cancelling and ready. The accepted snapshot is remembered during one close attempt. Save must succeed before proceeding; cancelled/failed saves leave the app open. New edits after a decision require a fresh decision. |
| Cancel controls match actual behavior | Cancellation tests assert no later Gemini calls/clip exports and a cancelled worker status rather than a generic error. |
| Error status must not use success colors | Status carries a severity property, with theme-specific error/warning/busy colors. Both themes have palette regressions. |
| No duplicate Discard prompt on close | Dirty project → Discard → cancel active work → close asks each question once. Async Save and failed Save have separate tests. |
| Full reconciliation history/filtering | SQL pagination/status/ID controls expose old unresolved requests and keep selection usable for reconciliation. |

## Verification and scope

Local validation: **185 tests passed**, MyPy passed all **46 source modules** on Linux and with the Windows platform configuration, Ruff critical checks and diff checks passed. Application self-test, Qt navigation smoke, real FFmpeg render self-test and bundled offline OCR inference passed. The existing CI matrix exercises Linux plus Windows scale factors 100%, 125% and 150%, uploads the page screenshots, and builds/smoke-tests the portable Windows application.

Fresh Qt offscreen captures cover nine pages × two themes × three sizes (54 combinations), plus populated receipt and geometry-change states at 1080×700. Representative views:

![Old unresolved receipt found through filtering](ui-audit-64a5716-fixes/receipt-filter-1080.png)

![Rebuilt landscape frame and red error severity](ui-audit-64a5716-fixes/frame-status-1080.png)

Live Douyin, Gemini and Postiz accounts, installed Windows voices, and interactive Windows desktop acceptance were not exercised. The resistant-descendant regression is specifically verified on Linux; it is not evidence for all Windows descendant topologies. Process diagnostics intentionally retain bounded tails, and old schemas can be reused for up to five minutes unless explicitly refreshed. Existing unresolved submissions remain unresolved until reconciled; the new parser does not invent missing provider IDs for historical rows. Schema and receipt changes are additive and retain existing database history.
