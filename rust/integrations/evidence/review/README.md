# Independent runtime and batch review checkpoint

Reviewer: `/root/port_integrations`, reading the unchanged Python runtime/process/batch implementation and the new native code without its author's reasoning. Root owns the implementation fixes except for the narrowly authorized batch `number()` function and test paths.

## Findings and verification

- Job records initially never retained reported progress, and a single report before blocked I/O was not timer-flushed. Root fixed shared record progress, periodic pending flush and callback-failure state. The current seven runtime tests include waiting-worker progress and retained final progress.
- Process callbacks initially waited for a newline/EOF, stripped line delimiters and discarded long line tails. Actual probe delivered a flushed partial message at 1,078 ms instead of original Python's 118 ms. After root's fix it arrives at 115 ms, with incremental stream contents/newlines retained.
- The first stream-decoding fix rejected invalid UTF-8; original callback decoding uses replacement. Current independent probe succeeds with raw `bad\xff\n` plus a Chinese character split across writes; callback contains `bad�\n中\n`, and returned raw stdout is unchanged.
- Escaped-descendant pipe cleanup is bounded. Current native probe times out and returns in 2.53 seconds; original probe returns in 1.871 seconds. This is cleanup-bound evidence, not a claim that the escaped detached process is forcibly terminated. Normal owned-tree cancellation is separately tested.
- Python whitespace controls in redaction were initially absent from Rust regex classes, leaking the synthetic `api_key\u001c=\u001cprivate123` example. Root fixed the Unicode classes and added counterexamples. Recompiled probe and runtime tests verify redaction.
- Relative subtitle `..` segments initially changed persisted batch payload/job identities. Root fixed the lexical subtitle path. A golden test compares the actual Python-generated job preimage after relocating only filesystem paths; mask order and numeric spelling remain original-computed.
- JSON root `{}`, `123`, `null` and `[]` now retain the original Vietnamese row-count validation message.
- Batch numeric normalization rejected blank C0 strings, Unicode decimal digits and valid numeric underscores. The authorized `number()` fix reuses domain Unicode helpers, distinguishes blank-strip semantics from nonblank `float()` semantics, validates underscore positions, retains Python error representations and finite/overflow categories. All 30 original-computed normalization cases pass; all earlier rows and the job preimage remain unchanged.

## Actual checks

- Native runtime: **7 tests passed**.
- Native batch: **7 tests passed**, including 30 normalization subcases, legacy defaults, rights before write, lease ownership fencing and real FFmpeg failure → retry → cancellation/release → successful retry with an existing orphan output. Original source and existing output bytes stay intact.
- Batch clippy with all targets and warnings denied passed.
- Python golden generator is migration-only and refuses to run if the original `src/douyinhehe` differs from its pinned reference commit.

The remaining noted compatibility edge was the resource environment parser accepting only Rust decimal syntax: original `int` accepts Unicode decimal digits and valid underscores such as `١`, `１` and `0_1`. This was reported to root; this reviewer did not edit runtime resource code. It is not waived by this report. Windows interactive/process acceptance remains separate from these Linux checks.
