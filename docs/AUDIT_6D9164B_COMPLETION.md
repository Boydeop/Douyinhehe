# Audit completion: baseline 6d9164b

This change addresses all confirmed findings and proposals in the pasted audit of `6d9164b8cf9391a1b8be93374c1e4f773e439966`. Earlier completion documents remain historical records. New reproductions, tests and Qt captures were made for this change.

## Confirmed correctness findings

| Finding | Implementation and acceptance evidence |
|---|---|
| RapidOCR settings button raises ModuleNotFoundError | Use the correct parent-relative import, performed inside the worker so import/asset errors reach the task error boundary. A regression clicks the actual button, executes the submitted task and verifies its result dialog; it does not just check callback existence. |
| JSON saturation 0 becomes 1; contrast 0 bypasses validation | `parse_manifest_row` normalizes both CSV and JSON separately from `BatchItem.validate`. Numeric defaults apply only to missing, null or blank fields. Finite zeros survive normalization; invalid zero contrast is rejected. Tests compare equivalent CSV/JSON, numeric/string zero variants and blank defaults. Boolean/non-finite color numbers are rejected. Zero trim-end has the same no-end meaning for both formats. |
| Valid CTA loses trailing words or exceeds the canvas | `layout_cta` measures actual font bounds, wraps words/over-wide tokens, checks width and height, and finds a fitting font without truncating lines. Rendering uses its immutable line/font/position DTO. Validation runs before FFmpeg; preview and final export retain the same design canvas. Tests cover the 129-character trailing-word reproduction, the font-90 headline, 140-character unbroken words and four canvas sizes, checking every character and measured bound. |
| Affiliate NaN/Infinity corrupt totals | Parse and aggregate commission with Decimal, reject non-finite/negative values before aggregation, and round each reported group to cents with ROUND_HALF_UP. Total commission sums those displayed groups; RPM uses the unrounded group amount and rounds to cents. Per-row commission is limited to 10^18 units to keep monetary arithmetic within its supported precision. Manual metrics/database result entry also reject non-finite money. Tests cover NaN/sNaN/Infinity variants, range rejection and exact decimal accumulation/rounding. |
| Nullable integer control returns float | Typed `SettingControl` retains the normalized schema kind; the same kind controls widget creation and value conversion. A nullable integer returns Python int, while disabled optional values are omitted. |

Report DTO monetary fields are now Decimal values; external JSON exporters should choose an explicit decimal-string or numeric conversion. The desktop summary and paged table consume these values directly. Existing SQLite product data is preserved.

## Performance proposals

| Proposal | Final behavior |
|---|---|
| Load cold channel schemas concurrently with a limit | At most four requests per load, shared existing cache, preserved channel order, per-channel error reporting and copied task context. Cancellation stops replenishing the request window and propagates from in-flight requests. Repeated UI clicks cannot create overlapping channel loads. Already-started HTTP calls finish their bounded request before cleanup. |
| Avoid loading all products and rebuilding a large string | Products use SQL LIMIT/OFFSET with 50 visible rows plus a one-row sentinel, rendered by the shared table model. Pages are loaded in a worker, and long values remain available through tooltips/resizable columns. A 121-product regression navigates all three pages. |
| Receipt SQL/JSON work should leave the UI thread | `SQLPageLoader` performs the bounded query and JSON preparation through a task. Filter/page generations discard stale results; old selections are disabled while loading. Read failures are reported once, obsolete cancelled failures do not replace current data, and the table remains usable after an error. Data loads when its page is visited. |
| Cache fonts and reuse them within rendering | Font discovery is cached; loaded fonts are cached by path and size with a 128-entry bound. Measured layouts have a bounded 256-entry cache. Each draw reuses one loaded face for all CTA lines. |

Run `python scripts/benchmark_overlay_queries.py` to reproduce the offline synthetic benchmark. It creates isolated temporary data/settings and mock HTTP requests. Measurements on the Cloud Linux host, Python 3.12:

| Workload | Before/reference | New measurement |
|---|---|---|
| 20 cold schemas, mock 10ms latency/request, three runs | Sequential 0.209757 / 0.210529 / 0.208512 seconds | Four requests: 0.053543 / 0.053491 / 0.053905 seconds; observed peak four concurrent calls, still 20 total calls |
| 10,000 product rows, including old full string construction | 0.291878s; peak traced Python allocation 16,626,576 bytes | One 51-row page: 0.000714s; peak 42,329 bytes |
| 50 repeated layout calculations | Clearing fonts each time: 300 font loads, 0.573356s | Reuse fonts: six loads, 0.523666s; reuse layout as well: six loads, 0.012864s |
| Receipt query with injected 150ms delay, 10ms UI timer | Synchronous call 0.150435s; maximum timer gap 0.157587s | Async submission 0.003355s; maximum timer gap 0.013505s |

These measurements demonstrate behavior for the stated synthetic workloads. They are not an end-to-end speedup claim or a measurement of a live Postiz account.

## Refactoring and interface proposals

| Proposal / UX finding | Implementation and verification |
|---|---|
| Separate manifest normalization from validation | Shared `parse_manifest_row` handles types/defaults/relative paths; the existing model owns licensing/media/business validation. Read errors retain their manifest row number. |
| Separate CTA layout from painting | `CTALayout` and `TextLine` expose lines, actual font size, background rectangle and measured bounds for direct tests. The painter and desktop CTA preview consume the same layout. |
| Standard callback error handling | Main-window on-action callbacks share `ui_action`, which logs/redacts pre-worker errors and alerts once. OCR import belongs inside its task. Worker error callbacks may explicitly mark an error handled, allowing background tables to suppress obsolete errors without duplicate dialogs. |
| Explicit SettingsForm control typing | Control union and typed field records replace an untyped controls dict. MyPy with followed imports passes; CI now runs this additional form check on Linux and Windows. |
| CTA counter, overflow feedback and faithful preview | The inspector shows character count, line count and effective font size, warns about automatic reduction/invalid input and disables export for an invalid current CTA. A readable enlarged crop of the exact rendered CTA panel previews wrapping; the existing FFmpeg preview shows its full-frame position. |
| Single-line status and flexible search | Status does not wrap, and the search field expands/shrinks with available space. The 1080×700 regression verifies the ready text fits and search retains usable width. |
| Clip list too short for many clips | A vertical splitter separates library and preview. Library height increases with clip count and can be dragged; it is no longer capped at 72px. Tests import 12 clips, resize the split and select the final clip. |

## Verification and limits

Local validation: **235 tests passed**, MyPy passed all **49 application modules**, and the form-specific MyPy check passed with imports followed, including the Windows platform configuration. Ruff critical checks, diff checks, application self-test, Qt navigation smoke, real FFmpeg render and offline OCR inference passed. New images cover nine pages × two themes × three sizes (54 combinations), plus populated CTA/library/product states at 1080×700.

![Readable complete CTA, resizable clip list and single-line status](ui-audit-6d9164b-fixes/cta-library-dark-1080.png)

![Paged product table](ui-audit-6d9164b-fixes/products-light-1080.png)

The existing CI matrix checks Linux and Windows at 100%/125%/150%, saves page screenshots and builds/smoke-tests the portable Windows application. Live service accounts, installed Windows voices and interactive Windows desktop acceptance were not exercised. CTA wrapping normalizes inter-word whitespace; oversized text is resized or rejected explicitly, never silently cut. No remote service was called by the benchmark or UI capture scripts.
