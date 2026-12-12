# Native domain library

`douyin_domain` contains application behavior independent of GUI, HTTP, model inference and the task runtime. It does not call Python. The sibling comparison crates are temporary PyO3 scaffolding, not application dependencies.

## Public interfaces

- `metrics::as_dict(&serde_json::Value) -> Result<Value>` accepts **plain application JSON**. Literal objects such as `{"$num":"NaN"}` stay dictionaries. `metrics::from_python_transport` is a separate comparison-only boundary for explicitly encoded Python values. Integer ratios retain unbounded precision; float division and round-to-two-decimals preserve Python's operation ordering and binary-float rounding. The four input values retain their original numeric/bool representation.
- `reports::{prepare_report, prepare_report_with_cancel, parse_report, parse_report_with_cancel}` return `ReportSummary`. `CampaignRow` and `ReportSummary` implement serde. Counts are `BigInt` and serialize as exact JSON integers. `commission` and `rpm_commission` are exact cents strings; never convert them through f64. `cvr_percent` is a JSON value so zero-click `0` retains its integer type while computed percentages retain float type. CSV paths, BOM/headers/field limits, row limits, grouping/order, 28-digit decimal context, half-up cents, signed zero and totals follow the reference cases. Cancellation is checked before validating each next row.
- `subtitles::{Caption, CaptionIssue, parse_srt, format_srt, trim_captions, read_srt, audit_captions, audit_srt}` use the original `start_end` / `text` fields. `parse_srt` follows the text parser and does not strip BOM; `read_srt` and `parse_srt_file_text` consume exactly one UTF-8 BOM and apply the original universal-newline file semantics, including CR-only files. `format_srt([])` returns the original single newline. Trim uses Python ties-to-even millisecond rounding. Readability checks preserve issue order and Python line boundaries.
- `glossary::{validate_glossary, default_glossary, load_glossary, glossary_path, glossary_document}` validate/trim/sort the Chinese/Vietnamese mapping. Storage names use Unicode 15.0 letter/number categories and the original explicit character range; limits count code points.
- `cta::{CtaStyle, load_preset, preset_path, preset_document}` preserve the existing integer-font UI preset fields/defaults and validation. `CtaStyle` is independent of the renderer's layout DTO.
- `postiz::{ProviderPost, ReceiptUncertain, parse_created_posts}` validate the complete documented response, preserve provider ordering/strings and retain valid partial receipts in an uncertain error. The HTTP layer must not auto-retry that error.
- `DomainError { kind, message }` is a typed error envelope. Its `Display` includes the kind for diagnostics; user-facing dialogs can display `message`. Native file-read/JSON decoder diagnostic wording and arbitrary Python-object constructor compatibility are not established by the pure-domain recording.

`data_root` passed to glossary/CTA path functions is the final `Douyinhehe` application folder, not the parent environment override. Persist `*_document` through the shared storage atomic writer. Domain does not duplicate the file publication implementation.

## Verification

Use the separately reviewed Rust Anything build documented in [tool provenance](../tooling/README.md). `affiliate-metrics-rs` records the unchanged original `Metrics` call through a transparent adapter; `domain-rs` records the original reports/SRT/QC/glossary/CTA/Postiz functions through a transparent adapter. Prior ambiguous recordings are retained in each crate's `provenance/pre-codec-fix/`.

Latest validated checkpoint:

| Check | Result |
|---|---|
| Metrics recorded gate | **331/331**, exact keys/types/errors/messages, no tolerances/known differences/dropped cases. Default held-out draws found no new input shapes; this is not full class coverage. |
| Domain recorded gate | **1,228/1,228**, exact comparison; 43 fresh + 50 perturbed held-out inputs also matched in the saved run. |
| Fresh native/reference characterization | **1,014/1,014**, every original result recomputed twice; compares object order, numeric types and float bits. |
| Rust library tests | **31 tests**, including cancellation precedence and actual regression findings. |
| Clippy and formatting | `cargo clippy --all-targets -- -D warnings`, standard formatting. |

Evidence lives in [evidence](evidence/). Run native checks with:

```sh
cargo test --manifest-path rust/domain/Cargo.toml
cargo clippy --manifest-path rust/domain/Cargo.toml --all-targets -- -D warnings
cargo build --manifest-path rust/domain/Cargo.toml --example oracle
.venv/bin/python rust/domain/tests/compare_reference.py --binary <cargo-target>/debug/examples/oracle
```

The characterization runner's answer data is always recomputed from the unchanged original and native implementation; it does not embed recorded answers in the port. Unicode Digit/Nd tables are standard-library Unicode 15.0 property data generated from the reference Python 3.12 Unicode database, not application answer fixtures.

## Explicitly open limitations

The independent Metrics probe compares **30,029** fresh calls and finds **one** remaining `frozenset` type-name mismatch because temporary bindings collapse set/frozenset. It is retained in evidence, never filtered or waived. Other unsupported Python-object marshalling cases (including Decimal/Fraction and bytearray distinctions) remain open too. The final native desktop is not a promise of a drop-in Python library. Do not describe these recordings as full original class/GUI/OS coverage or close registry obligations by implication.

Independent review of the full `metrics.rs`/numeric helpers is required along with reports/SRT. The gate's adapter size/coverage numbers do not measure all of the native library implementation or original source classes. Existing application and GUI obligations stay separately tracked.

The combined adapter benchmark is **not** an application speedup measurement: the original report adapter creates/reads temporary CSV files whereas the native comparison boundary parses its provided CSV text in memory. The old small Metrics benchmark included PyO3 crossing and was slower. No end-to-end performance claim follows from either.

## Reviewed product fixes

Independent review reproduced a native BigDecimal precision panic for out-of-range decimal exponents. Decimal constructor validity now checks Python 3.12 x64/libmpdec MAX_EMAX/MIN_ETINY and adjusted exponent before any precision arithmetic. Invalid constructors retain the row-wrapped InvalidOperation error; constructor-valid arithmetic overflow retains decimal.Overflow. Valid extreme zero/underflow inputs remain accepted. No panic is caught or suppressed to pass a test.

The same review found CSV double-BOM overconsumption, CR-only SRT file handling and nonprintable-Unicode integer error text. The native reader now consumes exactly one BOM, including when an unused extra column precedes the required columns; SRT file consumers share universal-newline parsing without changing direct-text parser behavior; invalid integer repr uses the pinned Unicode 15 categories and exact x/u/U escapes. Independent reviewer probes subsequently reported zero differences for all reported findings.

The three desktop SRT file call sites and Gemini file translation use the corrected helper. An actual CR-only file test and a mocked Gemini translation regression verify success, double-BOM rejection, preserved target data and no request for invalid source. All 16 integration contract tests passed. Whole-application/GUI acceptance remains separate.
