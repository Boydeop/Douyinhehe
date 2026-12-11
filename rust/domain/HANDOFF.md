# Domain checkpoint for integration and fresh review

Implementation and the reviewed product fixes are stable for root integration. No original Python application source was changed. No application/GUI/class obligation was waived, attested or hand-bound.

## Validated state

- Production crate: `rust/domain`, package `douyin_domain`; APIs are in [README.md](README.md).
- **31 Rust tests** pass; Clippy `--all-targets -- -D warnings` and formatting pass.
- **1,014 fresh original/native comparisons** pass with original behavior recomputed twice, preserving object order, numeric types and float bits. This includes four real CSV leading-blank-header regressions found after the first green run.
- Reviewed-tool Metrics gate: **331/331**, exact messages/keys/types, no tolerated/dropped/known differences.
- Reviewed-tool domain gate: **1,228/1,228**, exact; saved held-out run matched **43 fresh + 50 perturbed** inputs. The original transparent adapter's 56/56 executed lines are not coverage of every original class or application workflow.
- Independent Metrics probe: **30,029 calls**, 15,199 original successful outputs, **one unmatched frozenset type-name case**, retained and open. See evidence; never filter it or label full Python-library parity.

Saved logs and machine-readable results are in [evidence](evidence/). Both generated crates retain pre-codec-fix recordings under `provenance/pre-codec-fix`; cases were re-recorded from unchanged original behavior and input fixtures after the independently reviewed tool refresh.

## Comparison wiring notes

`rust/domain-rs` is temporary comparison scaffolding. Its manifest root is `../reference`, unit `domain_oracle.py`; this source package was necessary because the main repository analyzer omits the generated `rust/` tree. `native_entry` was notified that the gate is ready and that metadata must not be relocated without refresh/re-record/re-gate: the original error aliases `domain_oracle.Overflow` and `domain_oracle.CsvError` must remain resolvable. Do not infer that this adapter proves GUI/default-command coverage.

Exported `port.rs` functions must use unqualified `Result<Value, String>` for the current tool parser. The qualified `std::result::Result` spelling was interpreted as an ordinary serializable result, producing `{"Ok":...}` / `{"Err":...}`; that was fixed in port source and regenerated properly, with no hand edits to generated glue.

Use the reviewed comparison tool described in [tooling](../tooling/README.md), currently `/workspace/scratch/rust-anything-codec-target/debug/rust-anything` on Cloud. Do not run the uncorrected npm tool on the corrected recording protocol.

Native app consumers use `douyin_domain`, not the PyO3 comparison packages. Reports preserve money as cents strings, counts as BigInt/JSON integer and zero-click percentages as integer JSON `0`. Use `prepare_report_with_cancel` in a background task. SRT file callers use `read_srt` for BOM semantics; text callers use `parse_srt`. Publish glossary/CTA documents with the shared storage atomic writer.

## Remaining work for root

1. Reported native reports/SRT findings have been fixed and independently replayed with zero remaining differences: decimal exponent panic/error limits, double BOM, CR-only files and Unicode error repr. Preserve the regressions and the remaining whole-application review; an adapter gate is not proof of every source class/GUI behavior.
2. Integrate and exercise actual native GUI/media/publishing workflows. These are not closed by the domain gate.
3. Keep arbitrary Python-object temporary binding gaps explicitly open under the agreed final native-desktop scope. No further Python-VM emulation was attempted after the coordinator's direction.
4. File-reader/JSON decoder diagnostic wording and integer-only CTA UI DTOs do not establish a drop-in Python object API. Whole-app acceptance and registry decisions stay with root and the user.

Benchmarks are adapter-only. Original report characterization performs temporary CSV file I/O while native characterization parses provided text, so a green/faster benchmark is not an end-to-end performance claim.

## Approved consumer changes and regression checks

Root approved only three SRT-reader call changes in `rust/desktop/src/operations.rs` (prepare_export, srt_qc, translate) and one in `rust/integrations/src/gemini.rs::translate_file`. All now call `parse_srt_file_text`; Gemini's redundant manual BOM strip was removed. No other consumer logic was intentionally changed. The additional integration contract test checks an actual CR-only source, exact single-BOM handling, target preservation and no extra HTTP request. All 16 integration contracts and integration Clippy passed.

Original application Python sources and existing fixtures remain unchanged. The old 1,141-case recording is preserved under `rust/domain-rs/provenance/pre-reviewed-product-fixes/`; expanded cases were recorded from the unchanged original, never edited by hand.
