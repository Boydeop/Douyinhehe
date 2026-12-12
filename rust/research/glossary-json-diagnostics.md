# Glossary JSON diagnostics investigation — 2026-12-12 UTC

**No inspected parser supplies a drop-in match for the original Python JSON boundary.** A table translating serde error messages is insufficient. Fresh evidence also exposes accepted-input/value-model differences, so this is broader than wording. No original, native production source, existing bridge/case, decision, binding or waiver was changed by this investigation.

A scratch-only, independently testable proposal handles three prefix rules without parsing values. It is useful as a limited fidelity repair; it does **not** complete `load_glossary`, pass the direct bridge gate or close an application obligation.

## Fresh actual-file evidence

The migration-only driver is `glossary-json-evidence/probe.py`; native probe source and Cargo manifest are retained as text in that directory. Executable scratch project: `/workspace/scratch/glossary-json-research/`; binary: `/workspace/scratch/rust-target/debug/glossary-json-research`. It depends on the actual existing domain crate and current locked serde_json 1.0.157, reusing the existing target/cache. All fixtures/user-data are isolated below its supplied output directory.

The driver writes the exact UTF-8 bytes of each fixture, calls unchanged original `load_glossary` **twice**, and separately calls its actual `json.loads(Path.read_text(encoding='utf-8'))` boundary twice. It preserves Python numeric type/float bits, string/code points and ordered dictionary pairs in parse observations. The original default integer digit limit remains 4300. It compares exact original/native load values or exception class+message; native internal `kind`, full serde diagnostics/category/line/column and raw successful JSON are also retained. No tolerance or error suppression is used. The native protocol serializes successful parse results as raw JSON text so a 4301-digit native number cannot accidentally trip the *probe transport's* Python integer limit before comparison.

The curated **131 actual-file cases** cover empty/whitespace, objects/arrays/property and comma/colon boundaries, partial/invalid numbers and literals, strings/control characters/escapes, Unicode offsets, CR/CRLF, BOM, Python `NaN`/`Infinity`/`-Infinity`, duplicate/trimmed keys, nested non-string glossary values, lone/pair surrogates, recursion depth and the integer-digit limit. Current production native matches **29/131 and differs on 102**. These are fresh research cases, not edits to any existing recording.

`curated-131-inputs.jsonl.txt` holds input-only file bytes; `curated-131-observations.jsonl.txt` holds two-run-stable original observations and native results. Original source SHA is `38c2e97fbfc0dfe1c786fa5a73581ff6a964bbb071e9699ba1471c470fa78053`. Full provenance/hashes and exact failure indices are retained in `report.json` and `artifact-hashes.json`.

### Why serde Error alone cannot be translated correctly

These are actual observed pairs:

| Input | Same serde diagnostic | Required original diagnostic |
| --- | --- | --- |
| `[ ` | `EOF while parsing a list at line 1 column 2` | `Expecting value: line 1 column 3 (char 2)` |
| `[1` | `EOF while parsing a list at line 1 column 2` | `Expecting ',' delimiter: line 1 column 3 (char 2)` |
| `01` | `invalid number at line 1 column 2` | `Extra data: line 1 column 2 (char 1)` |
| `--1` | `invalid number at line 1 column 2` | `Expecting value: line 1 column 1 (char 0)` |

Unterminated strings need the opening quote position rather than serde's EOF position. Literal recognition and partial numbers consume different prefixes. For `{"😀":"é", bad}`, serde's key error column is 15 bytes; Python requires column 11, character offset 10. The input/context is necessary, not just `Error::line()/column()/classify()` or its display text. Serde's detailed `ErrorCode` is also private; public classification distinguishes only IO/syntax/data/EOF.

### Differences beyond malformed-JSON diagnostics

- Original accepts `NaN`, `Infinity` and `-Infinity` as floats. At top level glossary validation then raises the object `ValueError`; as a property/nested value it raises the term-pair `ValueError`. Current serde fails early with `JSONDecodeError`. Replacing tokens indiscriminately is unsafe: `{"x":NaN,}` must report a later property-name error, while `{"x":NaNx}` requires a comma-delimiter error at the suffix.
- `{"x":"\\ud800"}` and `{"\\udfff":"y"}` are accepted glossary string mappings by the original. Serde's UTF-8 `String`/`Value` cannot represent those lone surrogate strings. Valid surrogate pairs match. A string/data-model decision is required for complete fidelity; a diagnostic formatter cannot fix this.
- An object property containing 127/128 nested arrays parses in the original and reaches the existing term-pair `ValueError`; native Value decoding hits its recursion limit first. Merely disabling a guard would not prove safe/error-equivalent arbitrary nesting.
- A 4301-digit integer hits the unchanged original Python integer-conversion limit during parse; arbitrary-precision serde accepts it and later returns the term-pair `ValueError`. This depends on the pinned original runtime's configured digit limit.
- Valid normal string glossaries, duplicate keys, trim collisions, Unicode, escaped control characters and ordinary nested non-string validation were retained as success/neutral controls. All existing valid values remain untouched by the scoped proposal below.

## Source-level parser options

The survey is bounded to the following inspected implementations; it is not a claim about every crate in the ecosystem. Remote source URLs are immutable commit URLs in `survey-sources.json`; downloaded sources stay in scratch. No dependency was added to production.

| Option | Useful capability | Exact-compatibility limitation |
| --- | --- | --- |
| Current serde_json 1.0.157 | Existing dependency, preserved object order/arbitrary precision, mature normal JSON decoding | Private error codes; measured ambiguous errors and byte positions; Python constants/string model/limits differ. A plain mapping cannot succeed. |
| serde_json `RawValue`/ignored-value path | Existing source's `ignore_str`/`ignore_escape` can preserve escape spelling without requiring paired surrogates; raw lexemes could avoid immediate UTF-8 Value conversion | It still has serde grammar/errors, rejects Python non-finite constants, and does not decode/map those strings into the application's current string DTO. This is a potential building block, not a complete repair; only source inspected here. |
| Cached JSON5 1.3.8 | Public structured error codes/positions and non-finite numeric support | Its advertised/default grammar accepts single quotes, unquoted keys, comments, trailing commas, leading plus and other forms Python rejects. Additional strict grammar validation and diagnostic logic would still be needed; not a safe replacement. |
| Jiter, commit `d430e2994de9cc28e6e4f2b919417c46fd8f1e67` | Public error index/type, `with_allow_inf_nan`, streaming/skip/value APIs | `errors.rs` explicitly copies serde error codes/messages; its indices/structured API do not provide the original parser's grammar decisions. It also has an independent recursion limit. No exact corpus acceptance was claimed or benchmark/run performed here. |
| RustPython, commit `ae70461f6e31c00357fe7456e79f874b8f763f68` | Existing WTF-8 string scanner preserves lone surrogates and returns message/position | `rustpython_common::json::scan_string` is VM-independent **string-only**. Full object/array/number parsing lives in stdlib `JsonScanner`, constructs PyObjects, calls hooks and requires `VirtualMachine`. It is not a reusable standalone full parser. Even the inspected scanner's invalid-escape/control messages differ in source from this pinned original C scanner, so adoption is not automatically exact. |

Keeping serde for successful ordinary inputs plus a Python-compatible diagnostic validator is possible in principle, but that validator must track string starts, escapes, object/array states, number/literal prefixes, code-point offsets and the original's additional accepted values. That is substantial grammar work, even if it never allocates a complete generic decoded object. Borrowing RustPython building blocks would still require license/provenance review, adaptation and the full paired corpus. Embedding a Python VM merely to obtain diagnostics is not proposed.

## Minimal proven scoped proposal — still scratch-only

`scoped-proposal.rs.txt` implements three decisions that occur before any value is decoded:

1. If the decoded document starts with U+FEFF, return the same BOM message at offset 0. This directly mirrors active `json.loads` in Python's `json/__init__.py`; BOM after whitespace is deliberately **not** caught by this rule.
2. If the complete document consists only of the four JSON whitespace characters (space/tab/LF/CR), report `Expecting value` at its end. Empty input is included. Unicode whitespace, vertical tab/form feed and U+2028/U+2029 are deliberately excluded.
3. After leading JSON whitespace, an opening `{`, and JSON whitespace, the first object lookahead must be `"` or empty-object `}`. EOF or any other first code point gives `Expecting property name enclosed in double quotes` at that position. This directly follows original `JSONObject`'s first-key lookahead and fixes `{bad}` for the correct reason. No previous number/value/string can have caused an earlier, different error on this prefix. Later keys and other grammar remain delegated unchanged.

A scalar-position formatter follows original `JSONDecodeError`: count LF before the code-point index, with one-based line/column and zero-based `char` offset. The existing read boundary normalizes universal newlines before this step. The proposal contains no fixture names, saved answers or message table derived from serde's ambiguous errors.

The original 131 inputs and typed original answers remain exactly unchanged. An appended focused corpus covers every whitespace string of length 0–6 (5461), each original document prefixed with BOM (131), 1188 first-key prefix/whitespace/Unicode/control/suffix combinations, and eight negative controls. All original observations are evaluated twice. **6759 intercepted error cases match exactly, zero intercepted mismatches.** Four native unit tests and all-target clippy pass.

The complete stress corpus has 6919 cases. Unchanged production native still fails 6854; the scratch candidate still fails **95** (including **87 of the original 131**). Its 6824 matches largely reflect the exhaustive focused prefix corpus, not broad parser completion. `preservation-proof.json` records these distinctions. The check deliberately exits **1** while native mismatches remain; `failed-native-check.txt` is not a successful gate. Missing native child/stale-output tests fail closed as recorded in `negative-proof.json`.

The proposal can be reviewed and landed as a narrow error-fidelity improvement if desired, but cannot justify closing the glossary unit, hiding the remaining cases or bypassing held-out behavior. Complete parity remains open pending a grammar/value-model implementation decision and independently reviewed evidence. The generated PyO3 extra-argument grammar finding is separate and untouched.

## Reproduce

Run the retained driver with the existing scratch native probe or rebuild the supplied probe sources as their named Rust files in an isolated crate. Use the repository Python and existing Cargo target/cache/lock; do not replace application dependencies or original files.

```
/workspace/Douyinhehe/.venv/bin/python rust/research/glossary-json-evidence/probe.py --repo /workspace/Douyinhehe --binary /workspace/scratch/rust-target/debug/glossary-json-research --output /workspace/scratch/glossary-json-research/fresh-proof --preflight-corpus
```

Exit 1 is expected until native parity is repaired; inspect its report rather than treating an existing output file as success. The driver removes only its supplied output directory's prior generated report/observation files before running. All full 6919 observations also remain outside the repository at `/workspace/scratch/glossary-json-research/proof-final/observations.jsonl`; retained inputs/driver reproduce them deterministically. Parse JSONL by LF, not a Unicode `splitlines` operation.

The three reviewed prefix rules were subsequently integrated in the native
glossary reader. The application uses the structured original exception class
for those errors. The rebuilt actual domain probe reproduced 6,824 exact
results and 95 remaining mismatches on all 6,919 cases. The original domain
bridge gate passed its unchanged 1,228 cases. Full JSON behavior remains open.
