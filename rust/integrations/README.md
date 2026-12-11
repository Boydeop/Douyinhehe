# Native integration layer

`douyin_integrations` implements the application's Postiz/Gemini integration code in Rust. It does not load Python application modules. The separate migration comparison crate `../integrations-contract-rs` uses temporary PyO3 bindings to compare this native implementation with the original.

All synchronous methods belong on a bounded background worker. Production HTTP uses `reqwest::blocking`, HTTPS validation for Postiz, raw trimmed Authorization, no redirects, streamed multipart video uploads, and bounded request timeouts. `HttpTransport` is injectable for deterministic recording/local-server tests; test fixtures use synthetic keys and do not publish remotely.

## Public entry points

- `PostizClient::new(key, base_url)`; use existing default `https://api.postiz.com` in the application settings. `integrations`, `integration_settings(id, refresh, cancel)`, `load_channel_schemas(refresh, concurrency, cancel)` (1–4 concurrent requests; ordered results; TTL 300 seconds, 128-entry account/server/channel-isolated LRU), `posts(start, end)`, `upload(path)` and `schedule(...)`.
- `postiz::validate_postiz_url`, `schedule_timestamp`, `parse_created_posts`. Receipt errors carry valid partial post evidence; a malformed success is `ReceiptUncertain`, never safe permission to retry. Pure receipt validation is shared with `douyin_domain`.
- `channels::setting_fields` produces `SettingField` records. `normalize_control_value` mirrors original numeric bounds/precision, enum choices and text limits; views should apply it while editing so visible and submitted values agree. `form_values` omits disabled optional fields and retains integer types for nullable integer definitions. `selected_channels` adds explicit `settings.__type` and never invents provider configuration.
- `submissions::PublishRequest::capture_file(video, scheduled_utc, configurations, caption, base_url, expected_review_identity, cancel)` snapshots and verifies asset content. `key()` uses the storage crate's tested Python-compatible canonical serializer. `submit_captured(Arc<Store>, client, request, cancel)` maintains submission leases, records uploaded media before posting, prevents duplicate accepted/uncertain submissions and verifies the file again after upload. `SubmissionStore` is also available for independent adapters; implemented directly for `douyin_storage::Store`.
- `submissions::reconciliation_candidates(client, submission)` fetches the recorded schedule ± one day and matches exact time/integration/trimmed content. The UI must still refuse active leases or the wrong server, show the candidates, require explicit confirmation and update the receipt. It must never mark an uncertain result not-sent automatically.
- `gemini::GeminiClient::new(key)`, `translate(entries, cache, options, cancel)` and `translate_file(source, target, cache, options, cancel)`. `TranslationOptions` carries the explicit model, Free Tier opt-in, glossary, context and review flag. `Caption` reexports the domain SRT type. Translation batches contain 16 captions, preserve timestamps/order, use the original prompts and Python JSON separators/cache identities, optionally review each uncached batch, and stop on quota/error without model or paid fallback. The file helper reads UTF-8 BOM SRT and atomically publishes only a completed result. `TranslationCache` is implemented directly for `douyin_storage::Store`.
- `Error` carries `ErrorKind`, message, optional HTTP status and partial posts. Cancellation uses the shared `douyin_runtime::CancelToken`.

UI-level rights/source confirmations and final publish review remain mandatory. Capture the reviewed file identity before opening the confirmation modal and pass it to `capture_file` afterward. No method here grants permission to submit a real post.

## Verification commands

```sh
cargo test --manifest-path rust/integrations/Cargo.toml
cargo clippy --manifest-path rust/integrations/Cargo.toml --all-targets -- -D warnings
rust-anything build rust/integrations-contract-rs
rust-anything diff rust/integrations-contract-rs
rust-anything gate rust/integrations-contract-rs
```

The native crate has 17 meaningful tests: exact upload/schedule requests/callback order; cancel after upload without post; cache isolation; concurrent bound/order/percent encoding; nullable integer controls; Gemini batching/review/cache/opt-in/quota; uncertain receipt retention/no resend; real localhost multipart streaming and no redirects; persistent SQLite reopen deduplication; changed-file rejection; BOM SRT publication and target preservation on failure/cancel. Additional original-computed publishing fixtures cover all requested IDs, Python bool/integer deduplication, unhashable IDs before upload, cancelled verification and exact persisted states/request keys. These tests must be run explicitly: testing the bridge alone does not run a dependency's integration test target.

The recorded comparison boundary exercises the unchanged original URL validator, Postiz receipt parser (including exception class/message/partial evidence), actual Qt form value controls and original `translate_srt` with controlled Google responses, temporary SRT and cache. Its 63 cases compare returned captions, exact prompts/cache keys and original validation messages. Coverage reported by rust-anything is coverage of the **transparent recording adapter**, not all lines of `publisher.py`, `submissions.py` or the GUI. It is not a claim of complete application parity or live service acceptance.

## Recording control-flow correction

The initial gate correctly matched all 51 results but its static error-path scan flagged a synthetic dispatcher's `raise ValueError` that was caught inside the same adapter and returned as an error DTO. There was no uncaught failing input to add for that path. The dispatcher now constructs and returns the identical DTO directly, retaining errors-as-data semantics. Original application code was not edited. The old recording and gate report are retained in `evidence/`; the source was re-recorded through rust-anything using the same explicit inputs, default generated inputs and `--messages`. All 51 decoded recording entries are identical, with no cases dropped, tolerances or accepted differences. This is an adapter control-flow correction, not a business behavior change or waived error.

Any tool benchmark on this adapter is **not an end-to-end speedup claim**: the Python recording boundary constructs Qt controls and temporary files; the native boundary operates on reusable typed state/captions. Compare production workloads separately after GUI/file integration. Live Postiz/Gemini access, real channel authorizations and Windows desktop acceptance are not established by controlled fixtures.


## Publication review correction

A fresh application-boundary review found that filtering requested IDs to strings
could falsely accept a partial response when advanced JSON supplied a numeric
ID. The native scheduler now retains every expected ID, preserves Python's
hashable numeric/bool deduplication, rejects list/dict IDs before upload as the
original does, and keeps a partial/malformed result uncertain. `ErrorKind::Type`
remains non-definitive, matching the original ledger's handling of TypeError.
Eight end-to-end fixtures computed by the unchanged original verify exact
request keys, sent payloads, call counts, exception categories, partial receipts
and persistent status. The recorded comparison corpus grew from 51 to 59 cases;
every earlier answer is unchanged. No tolerance, accepted difference, dropped
case or waiver was introduced.

`classify_asset_error(anyhow::Error)` is the GUI verification boundary: it retains
an actual cancellation cause, validation errors and ordinary I/O categories.
`submit_captured` uses cooperative hash cancellation and that same classifier.
The desktop now displays actual target/settings details before approval and
prevents overlapping channel loads at the UI level; the library's per-call
concurrency contract remains unchanged.

## Remote receipt persistence correction

Accepted-receipt persistence runs in the same guarded operation as scheduling.
If the accepted write fails after Postiz returned IDs, the submitter attempts an
`unknown` write with those IDs/posts and uploaded media, retaining the original
owner token. A known remote success cannot become `rejected` or `not_sent` due
to a later local persistence failure. If the owner fence rejects the fallback,
the error propagates; the code never writes without an owner or resends.

Four expectations computed by the unchanged Python `submit_request` cover a
transient accepted-write failure, multiple provider posts, a rejected fallback
owner and partial-receipt owner loss. Each captures attempted store updates,
remote call count and blocked retry. These cases extend the comparison corpus
from 59 to 63 without changing any previous decoded recording entry.
`tests/generate_original_receipt_persistence.py` reproduces the expectations
offline; no external account or publishing operation is used.
