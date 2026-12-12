# Shared native text redaction

`douyin_redaction` owns the existing pure string transformation. The native
runtime keeps its `logging::redact` public API through a re-export; event logging,
rotation, filesystem access and process management stay in their existing modules.
The comparison bridge depends directly on this text crate, accurately expressing
the unit it checks.

The extraction preserves the pattern table and function body verbatim. Fresh
independent review confirmed identical code, log locking and event-log behavior,
and unchanged recordings. The bridge's ordinary exact gate passes239/239 with
all checks, including held-out cases; runtime1unit+7contracts and clippy pass.
No accepted differences, skipped cases or weakened gate settings were added.
Captured reports in `evidence/` identify their actual build snapshot; full-app
acceptance and model/Windows checks remain separate.
