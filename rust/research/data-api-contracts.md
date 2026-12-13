# Data, API and task contracts for the Rust migration

Research only, based on application commit `80ede5664f4b3b0d37368019853272dd572626df` (PR #20). This file records requirements; it does not assert that a Rust implementation exists or passes parity. Existing Python sources/tests remain the behavioral oracle. File references below are relative to the repository root.

## Inventory and required preservation

| Area | Existing behavior that must survive |
|---|---|
| Niche research | `core.py`: six Vietnamese niche names and Chinese keyword lists; five human scores in 0..100 weighted 0.30/0.25/0.20/0.15/0.10, rounded to one decimal. The score is a heuristic, not a platform prediction. Persist source research when registering a download. |
| Rights gate | `LicenseGrant.validate`: nonblank URL/local identifier, commercial and derivative flags, nonempty platform list; optional ISO expiry checked against current UTC date; optional proof file existence/hash. New database saves deliberately clear private creator/evidence/expiry/proof metadata. Render manifests retain expiry enforcement. Do not silently restore old private persistence or remove expiry validation. |
| Database | Same SQLite file and tables, historical IDs, source URL uniqueness, products/results, publication records, queued render payloads, translation cache and publishing submissions. Every API's sort/filter/paging behavior is observable. No import into an empty database in place of opening existing data. |
| Product metrics | HTTPS affiliate URL with host and no userinfo, trimmed names/links/campaign, nonnegative clicks/orders/revenue, finite revenue and orders <= clicks. Missing product update is an error. `Metrics` also validates views and produces CTR/CVR/RPM using Python floating arithmetic and round-to-even. |
| Affiliate CSV | UTF-8 BOM accepted; real `.csv`, <=10,000,000 bytes, <=100,000 data rows; required columns campaign/video_id/platform/views/clicks/orders/commission; nonempty identity strings; integer nonnegative counts, orders <= clicks; finite nonnegative decimal commission <=10^18 per input row. Aggregate by the three-part key, stable sort by decreasing unrounded commission. Equal commissions retain first-seen group order. Displayed commission is rounded half up to cents per group, RPM is rounded from unrounded commission, and the report total sums displayed group commissions. |
| Project documents | Version 1 UTF-8 JSON, <=10 MB, <=500 unique resolved clip paths, all source files exist, voice/subtitle `AssetRef`s verify before applying. All `ClipEditState` fields/masks/CTA/trim/output folder round-trip. Loading failure leaves the old project intact. |
| Save/switch | Detached current/in-flight/saved snapshots; completion saves its own snapshot only. Editing while background saving leaves the new state dirty. Before switching or closing, Save/Discard/Cancel must apply to the current payload; a newer change triggers another decision. Stale project-open callbacks cannot replace newer projects. |
| Immutable assets | SHA-256 streams in 1 MiB chunks, detects file identity changes during hashing, supports cancellation/progress, bounded 2,048-entry signature cache. Asset identity is SHA256 of resolved path + NUL + content digest. Generated assets publish a unique filename without replacing the chosen file or previous assets. Queue/project/publish verifies captured content before use. |
| File publication | UTF-8 text with LF, unique same-directory staging file, flush + fsync, atomic replacement, Windows transient sharing/permission retries. Temp files are removed after failures. The Rust implementation must be verified on NTFS, not just Linux rename behavior. |
| Publishing | Postiz integration discovery, per-channel schema/forms, explicit provider settings, uploaded media, future timezone-aware schedule, final user review, durable submission identity and complete receipts. No guessed settings or fabricated platform attribution. |
| Receipt history | SQL pages of 50 visible rows + sentinel; filter status (including unresolved unknown/sending), escaped literal prefix search of submission ID, sort by updated_at DESC then id DESC; JSON decoding stays off the UI thread. Selected stale rows are disabled during reload. Explicit reconciliation and explicit user-confirmed not-sent recovery remain available. |
| Settings | `QSettings("Douyinhehe", "Studio")`: appearance, CPU threads and window geometry. Existing data location and OS secrets remain discoverable. No secrets written to SQLite, project files or tracked files. |
| Diagnostics | Same CLI entry points; downloader/runtime/OCR diagnostics; redacted rotating event log and redacted export, retained worker error details; confirmations before destructive privacy scrub and downloader update. |

## SQLite compatibility details

`core.Store` opens `<user_data_dir>/douyinhehe.db`; `user_data_dir()` is `(DOUYINHEHE_HOME or APPDATA)/Douyinhehe`, otherwise `~/.local/share/Douyinhehe`. The override is a parent directory, not the final application directory. Preserve that extra `Douyinhehe` component.

The initializer creates `sources`, `products`, `publications`, `render_jobs`, `translation_cache`, `publishing_submissions`, then adds absent source proof columns and queue/submission `owner_token` and `lease_expires` columns under `BEGIN IMMEDIATE`. Current migrations use column introspection rather than a schema-version table. Existing database opens must not erase unknown columns or change their defaults. Foreign keys are enabled on every connection; lock timeout is 15 seconds. Connections are short-lived and transaction commit/rollback follows the context manager.

Indexes to retain: `render_jobs_status_id(status,id)`; partial `sources_downloaded_id(id DESC) WHERE file_path<>''`; `submissions_status_updated(status,updated_at DESC,id DESC)` and `submissions_updated(updated_at DESC,id DESC)`.

Render state machine:

- `pending -> running` selects the lowest ID atomically; increments attempts; issues a random owner token and 120-second lease.
- Heartbeat extends only a still-live, matching running lease. Finishing requires matching live owner/lease; a stale owner must fail, not publish completion.
- Success -> done; failure -> failed; release returns the matching running row to pending. Selected retry only changes a failed row. Recovery only requeues expired running claims, including old rows with lease 0.
- Immutable job keys depend on manifest content and verified assets. Legacy rows bind assets only if their original file identity still matches. Re-enqueueing changed content creates a different job.

Publishing state machine:

- Same `request_key` is claimed under `BEGIN IMMEDIATE`; new/previous rejected/not_sent can send. Existing accepted returns saved receipt without network; existing sending/unknown requires reconciliation.
- A sending claim has an owner token and 180-second lease, renewed every 10 seconds during sending. Manual reconciliation must refuse a currently live sending lease.
- Receipt progress stores uploaded media before the post request. Accepted stores every provider ID and integration mapping. Definitive local validation or HTTP 4xx becomes rejected; ambiguous network/5xx/malformed success becomes unknown, retaining partial evidence. Cancellation before sending is not_sent. Preserve current exception boundary behavior rather than adding automatic retries.
- Do not turn timeout into rejected/not_sent or auto-resend after restart. The external API write has no application-level guarantee that a timeout means no post was created.

Candidate: `rusqlite`, with parameterized SQL, explicit `TransactionBehavior::Immediate`, `busy_timeout(15s)` and per-connection `PRAGMA foreign_keys=ON`. Upstream maps Immediate to `BEGIN IMMEDIATE` directly [S1]. Merely adopting a Rust SQLite wrapper does not preserve these transactions/configuration automatically. Keep long hashing/network work outside the write transaction. Validate the exact old/new engine SQLite compatibility in packaging.

## Wire and identity contracts

`publisher.py`, `postiz_contracts.py`, `submissions.py` and fixture JSON are the immediate oracle; consult the checked-in fixture provenance in `tests/fixtures/postiz/README.md` before claiming compatibility with a later live Postiz API.

| Call | Required contract |
|---|---|
| Client | Validated HTTPS base URL; no username/password/query/fragment; raw trimmed API key in Authorization (no added Bearer prefix); redirects disabled; 120-second client timeout. |
| GET integrations | `/public/v1/integrations`; accept array or dictionary containing array `integrations`/`data`; reject unknown shape. |
| GET settings | `/public/v1/integration-settings/{quoted-id}`, percent-encode entire identifier including slashes. Require `output.settings` object. Cache by base URL + SHA256(trimmed API key) + channel ID, TTL 300 sec, LRU <=128, detached copies. Cold loads max four concurrent requests, keep channel order, channel-local failures visible, cancellation stops replenishing. |
| Upload | `/public/v1/upload`, multipart key `file`, real MP4/MOV, filename and MIME `video/mp4` even for MOV (current behavior), response requires `id` and `path`. |
| Create posts | `/public/v1/posts`, 90 sec; `{type:"schedule",date:<UTC milliseconds Z>,shortLink:false,tags:[],posts:[...]}`; dedup target ID, require `settings.__type == provider`; each post has `integration.id`, one value with trimmed `content` and image `[media]`. Verify asset again after upload and check cancellation before the write. |
| Receipt | Nonempty array of `{postId: nonblank string, integration: nonblank string}`. Exactly one unique receipt for every expected integration, no duplicate post IDs, no unexpected integrations. Partial/malformed HTTP 200 is `ReceiptUncertain`, not a safe-to-retry success/failure. Mapping follows integration, not response position. |
| Reconciliation | GET posts in schedule ±1 day; match exact instant, target integration and trimmed caption; only user confirmation marks a matching unique set accepted. Current server must match the receipt's recorded base URL. |

**Persistent identity trap:** `PublishRequest.key` changes `asset` to only `{sha256: digest}`, then hashes Python `json.dumps(payload, sort_keys=True, ensure_ascii=False)` using default `", "` and `": "` separators. Target list is deduplicated then sorted by string ID. A generic compact `serde_json::to_string` would produce different bytes, hence different request keys and potential duplicate posts when opening the same database. Build a dedicated, recorded Python-compatible canonical identity serializer or a reviewed backwards-compatible key migration; do not silently change the algorithm. Record nested settings, Unicode, floats, negative zero and object-key cases. Similarly preserve existing render/cache/asset identity algorithms where historical data references them.

Candidate: `reqwest` + `url` + `serde`/`serde_json`. `reqwest` defaults to following redirects (up to ten), so explicitly use `redirect::Policy::none()` [S2]. Record base URLs with path prefixes and channel IDs containing `/`, spaces, percent signs and Unicode: Rust URL joining/encoding can differ from `httpx`/`urllib.parse.quote`. Stream upload data rather than loading videos into RAM. Record actual status/error categorization rather than assuming Rust client errors map to Python's validation/network categories.

## Python semantic risks and crate choices

| Concern | Candidate and required proof |
|---|---|
| JSON/object order | `serde_json` defaults to BTreeMap order; `preserve_order` uses IndexMap [S3]. Use insertion order for report ties/settings presentation and explicit sorted canonical order only for existing hashes. Arbitrary JSON settings must not lose unknown fields. `null`, absent, false and zero are distinct. |
| Large numbers | Python int is unbounded; SQLite INTEGER is signed 64-bit and rejects overflow at binding. `serde_json` offers `arbitrary_precision` [S3]; use `num-bigint` if recorded report inputs need it. Do not silently clamp/overflow i64 or convert large report counts through f64. |
| Decimal money | `rust_decimal` has a 96-bit mantissa, scale 0..28 and explicit midpoint strategies [S4]. Existing per-row bound and totals fit its magnitude range, but Python Decimal accepts much smaller exponents/more input digits and arithmetic uses its decimal context. Therefore it is not a drop-in for every currently accepted string. Prefer a tested decimal-context layer using arbitrary precision (e.g. `bigdecimal`) or obtain an explicit user-approved domain constraint; never quietly round extra input precision. Match ROUND_HALF_UP group/RPM rules separately from float metrics. |
| Python float round | `f64::round` uses a different tie rule from Python round. Use a recorded compatibility implementation for score and manual metrics; do not blanket-switch all metrics to decimal because that changes existing results. |
| CSV | Rust `csv` supports headers and quoted fields [S5]; separately implement UTF-8 BOM handling, 10 MB/row limits, missing column/field errors, Python int/Decimal parsing and row-number messages. Test CRLF, embedded commas/newlines, blank/missing cells, Unicode and stable grouping order. |
| Datetime | Candidate `chrono` + timezone handling. Preserve UTC expiry dates and aware future schedules, UTC milliseconds with Z, equality across offsets, and chronological parsing used for reconciliation. Do not accept naive local times accidentally; DST ambiguity needs an explicit UI policy and fixture. |
| Paths | Rust PathBuf/OsString should carry OS paths; do not make every path a UTF-8 String and silently reject Windows/Linux names Python accepted. Record symlinks, relative/absolute paths, Unicode and Windows case/drive/UNC behaviors. Identity serialization and JSON path fields need a defined mapping for non-UTF-8 names. |
| Error model | Typed Rust error enums should retain the original class/category and user-facing Vietnamese messages where surfaced. A panic does not equal a caught validation error. Unknown fields/defaults should follow the original, not serde-derived defaults chosen for convenience. |

## OS credentials and settings are migration blockers until tested

`credentials.py` uses service `DouyinhehePro` and usernames `gemini`/`postiz`. Python keyring on Windows first reads a credential whose target is the service name; collision entries use `username@service`. It checks the stored UserName [S6]. The Rust keyring 3.6.3 Windows backend instead documents a default target `username.service`; it also offers an explicit custom target [S7]. Thus a naive `Entry::new("DouyinhehePro", "gemini")` can make all old keys appear missing.

Implement a Windows compatibility reader for the Python target lookup and UserName check, then a migration/write policy which avoids overwriting another username's secret. Verify with both keys stored, older primary/collision layouts, missing/deleted secrets and OS credential access denied. Do not export real secrets into fixtures. Rust keyring's newer major API is reorganized; choose/pin the actual release and backend features after this compatibility test rather than copying an old sample blindly. Linux Secret Service/macOS Keychain need corresponding installed-backend tests if they remain shipping targets.

QSettings stores platform-specific native settings [S8]. Preserve/import `appearance` and `cpu_threads` without requiring users to reconfigure; validate CPU count against affinity/cgroup limits and preserve `DOUYINHEHE_CPU_THREADS` precedence. Qt `saveGeometry()` is an opaque Qt format: a different GUI cannot claim to interpret it as a generic rectangle. Explicitly decide native QSettings compatibility vs a one-time import/fallback window placement. Verify the currently installed Windows/Linux store locations rather than guessing from the label alone.

Logging must retain redaction for cookie/set-cookie headers, Douyin session/signature parameters, Gemini API keys, bearer values, API-key/access-token/password forms and query credentials. Retain 2 MiB rotation, `.previous.jsonl`, UTF-8 JSON Lines, 60-character event/1,200-character message bounds, full traceback split into 1,000-character records, export re-redaction of legacy entries and refusal to overwrite the source log. Regex replacement semantics and Unicode character counts are part of parity; do not truncate UTF-8 by bytes.

## Async and cancellation obligations

- Resource concurrency: general I/O two workers, render/batch one, ASR one; download shares general. Render work must not block ordinary I/O; queued preview can run between batch clips. CPU thread budget applies to newly started engines.
- State transitions: queued/running/succeeded/failed/cancelled; every active task is retained and at most 200 finished tasks kept. Cancellation is cooperative and can carry a typed partial export result; preserve already completed outputs.
- Latest-request gates cover SQL pages, affiliate reports, project loads and batch counts. Changing a report pathname invalidates the pending result without requiring another import click. Late errors must not replace current success or produce duplicate alerts.
- Worker callbacks run on the UI thread. Callback exceptions become failed tasks and are logged/redacted; explicitly handled errors suppress the generic second alert.
- Progress coalesces at approximately 150 ms but final progress flushes even while worker waits. Do not rebuild all task rows for every progress tick.
- Closing waits for tasks to cancel and async project save; edits while save is running still require confirmation. Discard decisions already made are not repeated merely because close cancellation finishes later.
- Child-process cancellation owns and reaps descendants; output streaming/input is not replayed, diagnostic tails and memory are bounded. Do not equate dropping a Rust future with terminating an FFmpeg child.

## Equivalence/test migration plan

1. Keep the Python source/tests intact as reference and run its baseline in an isolated data/config/cache directory. Seed fixture databases from each legacy schema, including proof columns absent, owner/lease columns absent, mixed queue states, old receipts and Unicode records. Do not use a real user's database for record/replay.
2. Candidate first units: pure `postiz_contracts.parse_created_posts`, `affiliate.Metrics`, research scoring/URL validation, then structured affiliate import. They have controllable input/output/error boundaries. UI/stateful store/network units require adapters or full-app scenarios rather than pretending their unrecordable callbacks are pure exports.
3. Record original behavior (including failures) using rust-anything per-unit generated + explicit inputs and pytest-derived calls. Retain recordings unchanged. Add contextual fixtures for currencies/rounding, all invalid receipt variants, request-key bytes, Unicode, negative zero/NaN, oversized CSV, blank/zero/null fields and stable tie ordering. A passed gate proves only those covered cases.
4. Port data layer and run cross-language fixtures: open old DB in Rust, execute operations and compare queried schema/data against Python; open Rust-updated fixture in Python; forced crash/rollback; concurrent claim with two processes; stale lease owner; expiry; literal ID prefix escaping; SQL EXPLAIN index/page bounds. Compare data semantics, not entire SQLite file bytes.
5. Record HTTP requests/responses through a local controlled server with no real publishing. Assert exact path/auth/multipart parts/payload, no redirects, timeout classification, malformed/partial HTTP 200, reordered integrations, cancellation after upload, duplicate click/restart, and explicit reconciliation. Keep existing OpenAPI fixture provenance.
6. Test async completion permutations and filesystem changes with barriers, not sleeps alone. Preserve every scenario in `test_editor_callbacks.py`, `test_asset_submission_audit.py`, `test_cancellation_contract_audit.py`, `test_postiz_contract_audit.py`, `test_data_layout_audit.py` and `test_geometry_request_audit.py`; Rust unit tests alone cannot replace actual GUI/child-process tests.
7. Retain CLI flags `--version`, `--doctor`, `--self-test`, `--render-self-test`, `--ocr-self-test`, `--ui-smoke-test` and unknown-argument exit behavior. Record stdout/stderr/status and observable files independently of GUI automation. Port checks must test real Rust functionality, not shell out to Python diagnostics and label it Rust-complete.
8. A full replacement requires no Python fallback, every unit gate/replay and all obligations resolved, Windows portable smoke on actual packaged assets, Linux checks and DPI/UI regression acceptance. Pure JSON equality does not establish screen/media/OS-keychain equivalence.

## Decisions still needed

- Confirm the compatibility bar for exact existing error text/log structure and canonical identity bytes; preserving persistent identity keys should be mandatory to avoid duplicate remote effects. Changing or narrowing numeric input domains requires explicit approval, not a default parser choice.
- Choose GUI/settings migration strategy, especially QSettings geometry and CPU/theme import. Full feature preservation does not automatically specify pixel-identical Qt rendering.
- Choose Windows credential migration/read-write policy after the dual-key compatibility fixture. Explicitly define Linux/macOS support scope and acceptance hardware.
- Define how OS paths not valid Unicode are represented in the Rust model and existing JSON formats.
- Choose Rust decimal implementation only after accepted-domain fixtures expose the needed exponent/context semantics. Standard rust_decimal rounding options alone do not prove parity.
- Identify a controlled Postiz test server/account for optional live acceptance. No live write should be inferred from permission to rewrite the app; offline contracts can be completed first.

## Primary sources

- **S1:** rusqlite implementation: https://github.com/rusqlite/rusqlite/blob/master/src/transaction.rs (`TransactionBehavior::Immediate` -> `BEGIN IMMEDIATE`); connection configuration https://github.com/rusqlite/rusqlite/blob/master/src/lib.rs . SQLite locking/transaction semantics: https://www.sqlite.org/lang_transaction.html .
- **S2:** reqwest client builder timeout and redirect defaults: https://github.com/seanmonstar/reqwest/blob/master/src/async_impl/client.rs .
- **S3:** serde_json map order implementation: https://github.com/serde-rs/json/blob/master/src/map.rs ; `preserve_order`, `arbitrary_precision`, `float_roundtrip` features: https://github.com/serde-rs/json/blob/master/Cargo.toml .
- **S4:** rust_decimal representation and midpoint rounding strategies: https://github.com/paupino/rust-decimal/blob/master/src/decimal.rs . Python Decimal semantics/context/quantize: https://docs.python.org/3/library/decimal.html . Arbitrary-precision candidate: https://github.com/akubera/bigdecimal-rs .
- **S5:** Rust CSV reader documentation/source: https://github.com/BurntSushi/rust-csv/blob/master/src/reader.rs . Python JSON serialization defaults: https://docs.python.org/3/library/json.html#json.dump .
- **S6:** Python keyring Windows lookup and collision naming: https://github.com/jaraco/keyring/blob/main/keyring/backends/Windows.py .
- **S7:** Rust keyring 3.6.3 Windows target naming/custom target: https://github.com/open-source-cooperative/keyring-rs/blob/v3.6.3/src/windows.rs ; current project API overview https://github.com/open-source-cooperative/keyring-rs . Source API version matters.
- **S8:** Qt QSettings native formats and platform locations: https://doc.qt.io/qt-6/qsettings.html#platform-specific-notes ; geometry save/restore: https://doc.qt.io/qt-6/qwidget.html#saveGeometry .

The GitHub source pages for S1–S4 and S6–S7 were retrieved during research; docs.rs requests returned HTTP 403 in this environment. Documentation links are primary references, not claims that platform migration or live integration was executed.
