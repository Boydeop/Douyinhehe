# Native storage checkpoint

`douyin_storage` ports persistent primitives from reference commit `80ede56`.
The current source contains every `core.Store` operation and original table/index/
column-upgrade behavior, render/submission owner leases, source privacy semantics,
products/results, translation cache, publication/receipt history, SHA-256 assets,
atomic text publication, project documents/revision snapshots and OS preference/
credential compatibility code. Existing Python sources remain untouched.

Public APIs are re-exported from `src/lib.rs`; `Store` is cloneable path state and
opens a short-lived SQLite connection per operation. It is usable from background
threads. Public row DTOs use `serde_json::Value`; assets and project revisions are
typed. `load_project_with_validator` permits the editor to add the full media
preset/CTA-layout validation without creating a storage/media dependency cycle.

## Verified

- 15 Rust tests passed: 12 native contracts plus three differential tests checking
  ten captured original Store scenarios. Schema/data/ownership/retry/recovery/
  durable uncertainty/search, atomic assets/projects, cancellation/mutation during
  hashing and Python numeric equality are covered. Run `cargo test --manifest-path
  rust/storage/Cargo.toml`.
- Project conversion compares 44 original-computed cases: missing required keys,
  numeric strings/Unicode digits/booleans, falsy/JSON masks, constructor errors,
  Python string conversions and unknown fields. The additional AssetRef fixture
  compares 46 original cases including integer version coercion, large integers,
  path errors and non-expanded tilde paths. Relative results rebase only the
  recorded process cwd prefix. Assets remain verified separately by the loader.
- `cargo clippy --manifest-path rust/storage/Cargo.toml --all-targets -- -D warnings`
  passed.
- `rust/storage-identity-rs` compares a transparent `json.dumps(sort_keys=True,
  ensure_ascii=False)` + SHA256 oracle: exact **224/224**, gate passed, zero accepted
  differences/tolerances/dropped cases. Cases cover exponent thresholds, nested
  nullable settings, insertion/sort order, Unicode, negative zero and large ints.
  Its gate generated no additional held-out cases, so it proves the recordings.
- `rust/storage-project-rs` passes a separate normal exact gate, **53/53**, with
  messages and key order checked, 100% adapter line coverage and no accepted,
  tolerated or dropped differences. Only the comparison bridge restores the
  dataclass's `output_size`/`masks` tuples; product project files use JSON arrays.
  Its generator also found no new held-out inputs. Its bridge benchmark is slower
  than Python (approximately 0.41x); this is correctness evidence, not a speedup.
- Fresh benchmark including the comparison bridge: Python 12,634 ns/call; Rust
  17,438 ns/call; approximately 0.72x. This checkpoint does not claim an overall
  app speed improvement from the serializer microbenchmark.
- Store scenario normalization removes only generated identifiers and clock/lease
  values; business fields, statuses, sorting, payload text and attempts remain.
  Captured fixtures can be regenerated with `PYTHONPATH=src .venv/bin/python
  rust/reference/storage_store_oracle.py rust/storage/tests/fixtures/store-scenarios.json`.
  Do not regenerate them merely to make Rust tests pass.

Logs are retained in `evidence/`. The serializer bridge is temporary comparison
code; production storage never invokes Python.

## Still requires acceptance

This checkpoint does not claim a gate for all stateful Store behavior or a full
application lift. A fresh independent review, complete GUI workflows and native
Windows acceptance remain required. Windows credentials explicitly follow Python
keyring's primary `DouyinhehePro` target and `username@DouyinhehePro` collisions,
including UserName checks; the code has not yet been executed against Windows
Credential Manager. Linux Secret Service also needs a signed-in desktop backend
for live OS-keychain testing.

Known preference keys import from Windows QSettings registry or Linux INI. Qt's
opaque saved window geometry is retained as legacy data, not decoded as an egui
rectangle. macOS-native QSettings import is not implemented; no macOS acceptance
is claimed. Non-UTF-8 asset paths cannot be encoded by the original UTF-8 identity
format and are rejected explicitly rather than silently replaced.
