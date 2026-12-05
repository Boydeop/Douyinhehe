# Audit completion: baseline b6669c4

This change addresses every finding and proposal in the pasted audit of `b6669c46806f23843165b92437c1eb73e7be0fa8`. Earlier completion documents describe their respective historical changes.

## Correctness, refactoring and interface

| Finding / proposal | Implementation and acceptance evidence |
|---|---|
| P1: edits made while saving A disappear when B opens | Saving commits a detached snapshot, then checks the current payload again before switching. New edits trigger another Save / Discard / Cancel decision. Tests save brightness 0.2 while editing to 0.4, then exercise all three decisions: resave 0.4, retain dirty A, or explicitly discard. Edits arriving while a confirmation dialog is open also require a fresh decision. |
| Explicit project revisions | `ProjectVersions` distinguishes current, in-flight and saved snapshots; content capture advances the revision. Save completion marks precisely its snapshot saved. Newer edits remain dirty. Failed/cancelled saves clear the in-flight state and preserve edits. |
| Visible save / switch state | A dedicated Studio label names the project being read, saved or switched, explains that editing can continue, and reports retained edits or cancellation. The old project remains visible until confirmation completes. |
| P2: old affiliate A overwrites newer B | A request generation guards success, failure and cancellation. Changing the selected filename invalidates pending work immediately, including another request for the same path. Tests force A to finish after B and verify B's table and totals remain. |
| Shared obsolete-result handling | `LatestRequest` supplies generation checks and cancellation attachment for SQL pages, affiliate reports, project opening and batch counts. Existing SQL stale-result tests remain; a new test also completes an old project load after a newer one. |
| Affiliate report provenance | Separate labels show the actual viewed filename, load time and selected/processing/completed/error/cancel state. The full loaded path is available in a tooltip. A failed new import preserves the old table and its provenance. |
| P2: preflight ignores SAR and rotation | `VideoGeometry` derives storage size, SAR, counterclockwise rotation, display bounds and display aspect. Preflight evaluates display geometry. A real 720×1280 SAR 2:1 file reports 1440×1280, 9:8, and receives portrait/aspect warnings. Invalid SAR/rotation produces an explicit warning. |
| Shared geometry across preview, render and preflight | Preview and final render normalize pixels to square SAR before explicitly applying the same orientation. Input autorotation is disabled and rotated input display metadata is cleared to prevent double rotation. Real FFmpeg tests cover SAR, rotation, their combination, output geometry and red/blue orientation agreement between preview and export. |
| Clearer preflight results | The interface displays storage dimensions separately from SAR, rotation, display dimensions and ratio, followed by warnings and CTA guidance. Raw probe metadata remains in the programmatic result. |
| Literal export newlines | Batch confirmation and completed-export dialogs now contain actual line breaks. A regression exercises both dialogs and rejects literal backslash-n text. |

Rotated normalization uses FFmpeg's `-display_rotation` input option (FFmpeg 6 or newer). The official Windows build bundles FFmpeg 9.0.2. Missing rotation defaults to zero; missing SAR defaults to square pixels. The unprobed low-level command builder retains its legacy optional-geometry behavior; application preview and render always probe and pass geometry.

## Performance proposals

| Proposal | Final behavior |
|---|---|
| Stop scanning the complete F2 MP4 history twice | Each invocation owns a fresh `F2-*` subdirectory. The matching worker returns an atomic versioned JSON list of relative files from that directory. The client validates size, count, path containment and actual playable media without scanning the parent history. Tests forbid parent `rglob`, preserve old files and exercise the worker CLI/result protocol. |
| Source history should load in SQL pages off the UI thread | The source library uses `RecordTable` and `SQLPageLoader`, querying 50 visible rows plus a one-row sentinel. It loads when visited. A 121-row regression navigates three pages. |
| Batch SQL, JSON and counts should leave the UI thread | Queue rows and payload decoding run through `SQLPageLoader`; a separate latest-request task updates the summary on explicit refresh/mutations and batch completion. Per-clip page refreshes skip grouped counts. Queue chaining only asks for the indexed pending count. A regression verifies SQL/JSON/count execution on workers and no repeated count for a page-only refresh. |

The F2 application and worker must come from the same release; an old worker without the result protocol fails explicitly. Existing download folders are preserved. Repeated requests use separate invocation folders, so they can produce separate copies; failed or cancelled downloads can leave partial files in their own folder. No migration or deletion of history is performed.

Run `python scripts/benchmark_history_discovery.py` for the isolated offline benchmark (synthetic files and SQLite rows). Measurements on Cloud Linux / Python 3.12, with a warm filesystem:

| Workload | Reference | New measurement |
|---|---|---|
| 10,000 historical MP4s plus one new MP4; three runs | Two history scans examine 20,002 files: 0.605439 / 0.541113 / 0.553949 seconds | Session result examines one file: 0.002076 / 0.000845 / 0.000665 seconds |
| 10,000 sources | Full query plus joined text: 0.098493 seconds; 6,147,570 bytes peak traced Python allocation | 51-row page: 0.000719 seconds; 26,713 bytes |
| 10,000 jobs, 500 pending | 100 grouped count queries: 0.060094 seconds | One grouped query: 0.000661 seconds; 100 pending-only queries: 0.009801 seconds |

These timings measure discovery/query overhead only. They exclude network transfer, media validation and rendering and do not establish an end-to-end speedup.

## Validation and limits

Local validation: **262 tests passed**, including the 27 new regression cases; MyPy passed **51 application modules**, and form-specific typing passed with imports followed on Linux and the Windows platform configuration. Ruff critical checks, compile/diff checks, application self-test, Qt navigation smoke, real FFmpeg render and offline OCR inference passed.

Qt offscreen captures cover nine pages × two themes × three sizes (54 combinations), with additional populated source/queue/report and project-switch states. Studio contains 12 clips at 1080×700. The CI matrix also exercises Linux and Windows at 100%/125%/150% and builds/smoke-tests the portable Windows application.

![Edits remain visible during save-to-switch](ui-audit-b6669c4-fixes/switch-saving-light-1080.png)

![Loaded report provenance and completion state](ui-audit-b6669c4-fixes/report-provenance-light-1080.png)

![Storage dimensions and actual display ratio](ui-audit-b6669c4-fixes/preflight-display-light-1080.png)

Live Douyin/service accounts, installed Windows voices and interactive Windows desktop acceptance were not exercised. The F2 protocol is tested offline with a controlled upstream CLI; it does not establish live service availability.
