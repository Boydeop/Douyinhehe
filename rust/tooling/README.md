# Comparison tool provenance

The migration uses Rust Anything 5.2.0, with a separately reviewed Python codec correction against upstream tag `v5.2.0`, commit `380836253247a1da9d425f5e5593f4c884e9b9c2`.

The unmodified tool collapses ordinary Python dictionaries such as `{"$num":"NaN"}` into special-number transport values. That produced genuine Metrics mismatches despite an initial passing 41-case gate. The attached [patch](rust-anything-codec.patch) escapes literal marker-shaped dictionaries through the existing `$dict` pairs protocol. It does not alter application behavior, comparison tolerances, case acceptance or verdict rules.

Independent review found and corrected a regression in custom serde argument conversion before adoption. Direct `Value` and its supported containers use escaped transport; custom `arg<T>` retains upstream ordinary-map semantics. A `Value` nested inside an arbitrary custom serde type retains the pre-existing ambiguity. Decimal/Fraction, set/frozenset and other documented unsupported Python types are not made equivalent by this correction. Application JSON APIs distinguish plain JSON from explicitly encoded Python transport.

Root independently inspected the final diff and reran five recording-driver tests, 19 Python-codegenerator tests and one real generated/compiled PyO3 integration test. All 25 passed, together with targeted Clippy and formatting. Tests cover literal versus actual special values, Unicode/surrogates, containers, insertion order and custom serde reserved/nested/flatten/untagged fields. The new regressions failed against the uncorrected code. No published upstream installation or repository was changed.

Patch SHA-256: `161038480417a33a40ff915f16f244919f6baf16aca6f019549e6ada468be116`.

Reproduce in a separate checkout, using your installed Rust and Python:

```sh
git clone --depth 1 --branch v5.2.0 https://github.com/erkamyaman/rust-anything rust-anything-review
cd rust-anything-review
git apply /absolute/path/to/Douyinhehe/rust/tooling/rust-anything-codec.patch
cargo test --lib harness_py::tests
cargo test --lib codegen_py::tests
cargo test --test python_marker_dictionaries
cargo clippy --lib --test python_marker_dictionaries -- -D warnings
cargo build --bin rust-anything
```

Use the resulting binary explicitly, refresh comparison scaffolding and record original behavior again from the unchanged sources and inputs. Preserve prior recording provenance; never repair a case by editing its expected answer. New gates must state the actual recording counts and transport limits. A tool gate on an adapter does not establish coverage of the whole original class, GUI or application.

Cloud-only build path: `/workspace/scratch/rust-anything-codec-target/debug/rust-anything`. This tooling is a development dependency, never shipped in the desktop application.
