# Proposed fresh hash at asset verification

Status: reviewable proposal only. The active application's critical hash-verification policy is unchanged; the separate ordinary Windows identity fidelity correction is recorded in `rust/storage/evidence/windows-file-identity/`. Apply neither this patch nor an intentional-difference waiver without the user's explicit decision required by the migration skill.

## Observed failure

Actual Windows run [48993563860, job150693411187](https://github.com/Boydeop/Douyinhehe/actions/runs/48993563860/job/150693411187), commit `3625424`, executed the unchanged Python implementation and native implementation separately through 256 immediate `original` → `changed!` same-length rewrites each. The unchanged original accepted **239/256** changed files; native accepted **238/256**. These are measured counts, not accepted differences or a new parity baseline.

The recorded accepted native cases show that path metadata, opened-handle metadata, `GetFileInformationByHandle` and `FILE_BASIC_INFO` all report the same last-write/creation time; even `ChangeTime` is unchanged. The original's cached tuple likewise remains unchanged while the independently read content digest differs. A timestamp collision makes a metadata-keyed cache insufficient for this critical integrity check. Switching to another observed timestamp API cannot fix those cases.

The exact API annotations are retained under `storage-integrity-evidence/`. All 256 raw cases per implementation remain in the CI artifact `16624663749`; its signed storage endpoint returned403 locally, so the local evidence does not claim to contain those unavailable raw files. The summary helper now emits at most two representative failures per implementation, preserving every raw case while leaving room below GitHub's per-step warning cap for the same-file identity observation.

## Proposed behavior

[storage-integrity-proposal.patch](storage-integrity-proposal.patch), rebased on the ordinary Windows identity correction (exact baseline file hashes are retained in provenance), adds an uncached streaming SHA-256 helper and uses it in `AssetRef::verify_with`. Normal `file_sha256[_with]` retains its cache for valid files. When critical asset verification detects a digest mismatch, it evicts every cached signature for that canonical path, so importing the changed file again captures its current digest. Unrelated cache entries retain their values and relative LRU order. The uncached helper itself still neither reads nor writes cached digest entries. Asset verification checks the actual current bytes even when the metadata-keyed cache contains the captured digest. Changed content returns the existing `ValueError` before upload in the current submission flow. The original Python source, recorded cases, bindings, tolerances and known-difference settings are untouched.

This intentionally rejects changed assets that the original sometimes accepted. It is therefore a proposed safety correction requiring the user's explicit intended-difference decision, rather than a claim that the original behavior was reproduced exactly.

The same streaming loop preserves cancellation checks, progress callbacks, a 1 MiB buffer and the existing before/after identity guard. It adds one full sequential file read per critical `verify` invocation. Existing Postiz orchestration verifies twice: before any network call and again after upload, before scheduling. Thus a complete scheduling attempt can perform two fresh scans; this proposal does not remove either check. Ordinary hashing and initial capture keep their cache behavior for valid files; only a detected critical mismatch invalidates entries for the changed canonical path. This metadata-only invalidation adds no full scan to valid verification.

## Verification in the isolated copy

Source copy: `/workspace/scratch/storage-integrity-proposal`; the proposed critical hash-verification behavior is not active. The copy includes the ordinary Windows identity correction and current credential code.

- 21 storage tests pass, including two new regressions.
- 17 existing integrations tests pass, including changed-asset rejection before any network call.
- Storage and integrations all-target clippy pass with `-D warnings`; formatting passes.
- The new deterministic regression recreates the observed stale-cache entry using the exact original/native diagnostic hashes. Normal hashing demonstrably returns the stale digest while proposed asset verification rejects the changed bytes.
- A negative control restoring only the original cached verification fails that regression; the proposed verification passes.
- The collision regression now covers rejection → recapture of the changed digest → successful verification with unchanged metadata and no process restart. It also verifies that two unrelated cache entries keep their exact values and relative LRU order.
- A second negative control omitting only mismatch eviction fails at recapture: it returns the old digest. With eviction, the full recovery workflow passes.
- The streaming regression verifies actual progress and cancellation with a warm cache.
- `git apply --check` succeeds against the active source. Proposed Windows execution is not yet established by the Linux tests.

Logs, provenance and patch digest are in `storage-integrity-evidence/`. The ordinary Windows FILETIME/Unix epoch and extended-volume DTO correction is outside this proposal; its separate evidence is in `rust/storage/evidence/windows-file-identity/`. The proposed hash patch has been rebased onto that correction without activating fresh verification.

## Why the proposal is not active

The user-invoked [rust-anything SKILL.md](https://github.com/erkamyaman/rust-anything/blob/78f84efb25549b76869c363a20f0f7173f972236/skills/rust-anything/SKILL.md), also read locally at [/tmp/rust-anything-SKILL.md:264](/tmp/rust-anything-SKILL.md:264), states: **“A port keeps behavior, bugs included.”** It then states: **“An intended difference (the bug fix that follows a passing `gate`, or a value Rust cannot hold, such as a lone surrogate) needs the user's yes first”**. That explicit requirement applies because the new verification intentionally rejects changed files that both observed implementations sometimes accepted. Preparing and testing this isolated patch does not activate that difference or add any waiver.
