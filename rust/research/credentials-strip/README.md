# Credential whitespace proposal

The applied patch changes only save-value
validation and normalization to the existing `douyin_domain::text::strip`, keeping
name validation and OS-backend selection unchanged. It factors pure validation so
the regression never constructs an OS credential entry.

The unchanged Python `credentials.py` uses `str.strip()`, which removes U+001C
through U+001F as whitespace. Rust `str::trim()` does not. The current Rust save
therefore accepts an all-control-whitespace value and retains those controls around
an otherwise valid synthetic value. This is a proven input-fidelity issue, not a
proposal to change credential policy.

`oracle.py` imports the unchanged original with a process-local fake `keyring`
module. Its only write entrypoint captures arguments in memory; read/delete
entrypoints fail. Both original runs agree for all 37 cases: 34 invalid values
fail with the original ValueError/message before any backend call, and three
synthetic nonempty values demonstrate normalization/name retention. No real key or
credential entry is read or written. `original.json` records those results and the
original source hash. One Rust test checks the same 37 values against pure proposed
validation in an isolated copy of the storage sources; it passes. That result was followed by a full storage test and clippy run on the applied source. The
37-case check exercises validation without accessing any OS credential store.

The applied source passed all 16 storage tests, formatting and all-target clippy
with warnings denied. Source changes and signatures are
recorded in `provenance.json`; `isolated-test.txt` retains the actual compiler/test
output.

## Windows source audit, limited to interoperability shape

The installed unchanged reference uses Python keyring **25.7.0**. Native code pins
Rust keyring **3.6.3**. Primary sources are
[Python WinVaultKeyring](https://github.com/jaraco/keyring/blob/v25.7.0/keyring/backends/Windows.py)
and [Rust Windows backend](https://docs.rs/keyring/3.6.3/src/keyring/windows.rs.html);
local source hashes are retained in `provenance.json`.

- The application UI uses the fixed ASCII usernames `gemini` and `postiz` and
  service `DouyinhehePro`. Native Windows constructors explicitly select that
  service as the primary target, and `username@DouyinhehePro` for collision
  backups, rather than the Rust library's incompatible default `username.service`.
- Both implementations retain username metadata, protect another user's primary
  value on ordinary saves, and return an empty string for a missing credential.
  Native deletion checks both ordinary targets and treats missing entries as
  successful, matching the application's wrapper around PasswordDeleteError.
- Python's backend documents UTF-16 writes. Rust's implementation converts valid
  Unicode strings to UTF-16 code units, serializes the blob little-endian and
  decodes UTF-16 on reads. That supports the intended ordinary Python-written
  Windows layout by source inspection; it is not an executed Windows acceptance
  result.

Some implementation details differ outside that demonstrated ordinary path:
Python also creates a backup on same-username overwrite, permits an empty username
to resolve the primary credential, does not recheck compound-lookup usernames, and
has a UTF-8 fallback when UTF-16 decoding fails. Rust's library validates some
metadata limits using UTF-8 byte counts. These observations alone do not prove a
regression in the application's fixed-name save/get/delete sequence; no backend
change or waiver is included. Third-party blobs, malformed encoding, custom/very
long usernames, simultaneous vault modifications, access-denied behavior and
actual Windows credential-manager interoperability remain unverified here.
