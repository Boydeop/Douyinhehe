# Native Metrics domain — first migration slice

This additive library computes the existing affiliate `Metrics.as_dict()` behavior in Rust. It has no GUI, task runtime, network, filesystem operations, Python runtime dependency or application entrypoint. The Python application remains the default and is unchanged. No cutover is included.

```rust
use douyin_domain::metrics;
use serde_json::json;

let report = metrics::as_dict(&json!({
    "views": 1000, "clicks": 17, "orders": 2, "commission": 2.675
}))?;
assert_eq!(report["ctr_percent"], json!(1.7));
# Ok::<(), douyin_domain::DomainError>(())
```

`metrics::as_dict(&Value)` accepts ordinary application JSON. Marker-shaped literal objects such as `{"$int":"1"}` remain objects. Counts use arbitrary-precision integers, boolean inputs preserve their type, percentage arithmetic follows the original operation order, and decimal rounding applies to the exact binary float (including `2.675 → 2.67`). Derived non-finite/negative-zero floats use explicit JSON tags `{"$num":"Infinity"}`, `"-Infinity"`, `"NaN"` or `"-0"`; they are not silently converted to null. `DomainError { kind, message }` preserves the error category and message.

`metrics::from_python_transport` and the numeric helpers retain the separately identified migration comparison protocol. This protocol is **not** the plain JSON input API. The library source is unchanged from the reviewed metrics/numbers implementation on the broader experimental branch; this PR adds only those modules and the shared typed error envelope.

## Same-data shadow

The test-only `metrics_shadow` example reads requests on stdin and returns native results. `tests/shadow_metrics.py` independently calls the unchanged `src/douyinhehe/affiliate.py` on the same data twice per case, then compares key order, Python numeric types, float bits and exact exception category/message. It also checks that the original did not mutate its input. No expected answers are compiled into the library or retained in the fixture.

The input-only fixture preserves **all 331 ordered inputs** of the prior reviewed Metrics characterization, including duplicates, errors, large integers, non-finite values, containers and literal marker dictionaries. It adds 24 plain-JSON API checks and 2000 fixed-seed fresh numeric cases. Its codec reconstructs only the explicitly supported comparison values; NaN inputs in that protocol are canonical values rather than an arbitrary NaN-payload transport. Result float comparisons remain bit-exact.

```sh
cargo fmt --manifest-path rust/domain/Cargo.toml --check
cargo clippy --locked --manifest-path rust/domain/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path rust/domain/Cargo.toml
cargo build --locked --manifest-path rust/domain/Cargo.toml --example metrics_shadow
python rust/domain/tests/shadow_metrics.py --binary rust/domain/target/debug/examples/metrics_shadow
```

Use the actual target path if `CARGO_TARGET_DIR` is set; add `.exe` on Windows. Python 3.12's standard library is sufficient for the shadow; no application extras, model downloads or services are needed. CI runs the real native checks and shadow on Ubuntu 24.04 and Windows 2022 with Rust 1.100.1. A subprocess failure, missing output, unstable original or any comparison difference fails the shadow.

## Provenance and explicit scope

Base: `origin/main` commit `80ede5664f4b3b0d37368019853272dd572626df`. The unchanged original `affiliate.py` SHA256 is recorded in `tests/provenance.json`, alongside the input fixture and native source hashes. The 331 inputs are projected from the prior exact recording without carrying its answers or generated PyO3 code. Original application tests and fixtures are untouched.

This PR does **not** reproduce the whole `rust-anything gate`: generated scaffold, recording answers, app registry, held-out/tool evidence and whole-app acceptance remain on the experimental migration branch. The same-data shadow here is an independent contract check, not a renamed tool gate. It establishes this declared native JSON/explicit-transport surface, not complete Python dataclass/property/constructor/GUI behavior.

Arbitrary Python objects are outside this JSON library API. Known temporary-binding gaps remain open, including Decimal/Fraction/bytearray handling and the set/frozenset type-name distinction. Reports/CSV, SRT/QC, glossary/presets and their JSON/file diagnostics, storage, HTTP, media, desktop, launch/build/release cutover and packaging are deliberately left for later small slices. No omission here waives an application behavior or closes the broader migration obligations. There is no end-to-end speedup claim.
