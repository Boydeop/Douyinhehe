# Native developer helpers checkpoint — 2026-12-12

Four native executables replace the application-owned developer-helper workloads:
`benchmark_history_discovery`, `benchmark_overlay_queries`,
`benchmark_task_resources`, and generic `ci_check`. Original Python files and
existing application/unit recordings remain untouched. Implementation source is
frozen for the coordinator's combined review.

Final verification on Linux x86_64 with Rust 1.100.1:

- `cargo fmt --manifest-path rust/devtools/Cargo.toml --check`: passed.
- `cargo clippy --locked --manifest-path rust/devtools/Cargo.toml --all-targets -- -D warnings`: passed.
- `cargo test --locked --manifest-path rust/devtools/Cargo.toml`: **7 functional contracts passed, 0 failed, 0 ignored**, 21.61 seconds. The suite builds all four executables and executes all three complete benchmark workloads.
- `cargo metadata --locked --manifest-path rust/devtools/Cargo.toml --filter-platform x86_64-pc-windows-msvc --format-version 1`: resolved without changing the lock. This is dependency-graph validation, not a Windows execution claim.

All builds reused `/workspace/scratch/desktop-full-target`; no new full-model
target or OCR/ASR model features were built. The local miniaudio bindgen
environment used `BINDGEN_EXTRA_CLANG_ARGS=-isystem /usr/lib/gcc/x86_64-linux-gnu/14/include`.

The functional contracts validate the unchanged originals' result-field schemas
and sample counts, native workload counts, actual cache requests/overlap,
actual font loads, final coalesced progress, captured output bounds, real saved
500-clip project contents, scratch output paths, and check-wrapper exits and
Unicode annotation escaping. Native benchmark children execute with an empty
`PATH` and no `PYTHONPATH`. Sentinel pre-existing databases and a video remain
byte-for-byte unchanged after every CLI run.

Retained final native runs are under `evidence/native-run1/`; the actual saved
project is copied as `project.json`, while the JSON method metadata also names
the retained scratch original. Observations from this debug run:

- History discovery examines 20,002 entries across two snapshots versus one
  native F2 session result. Both sources/products workloads query 10,000 rows
  versus a 51-row page.
- Each schema-load sample makes 20 actual offline transport calls, with measured
  peak overlap 1 or 4. Cache phases make 20, 0 and 20 calls.
- The process fixture emits 16 MiB total. Full capture returns 16 MiB; native
  bounded capture returns 2 MiB. The 10,000-report burst retains final `9999`.
- Fifty CTA calls per mode observe 300 actual font loads when cold and 6 for
  each reuse mode. These counts come from actual FreeType face creation.
- Receipt sync/async submit times were 152.359 ms / 0.155 ms; observed heartbeat
  gaps were 162.666 ms / 13.662 ms, with controlled 150 ms query latency.
- Five actual 500-clip snapshots had a 29.936 ms median and compact JSON size
  190,529 bytes. Background project save submission took 48 ms; 33 real egui
  frames were observed with a controlled 200 ms save delay. The saved project
  and its `renders` output folder remain inside retained scratch storage.

These are measurements of their respective engines, not byte-exact timing,
allocation or Qt/egui equivalence. `peak_bytes` measures sampled process RSS/
working set, not Python `tracemalloc`; debug values are not release speed claims.
Two unchanged-original runs are preserved separately, with source hashes and
commands described in `evidence/PROVENANCE.md`. No timing tolerance, known-diff
waiver, altered original result or dropped input was used. This bounded helper
checkpoint does not close the whole-app registry/lift or physical Windows GUI,
voice, model or portable-package acceptance.

`evidence/source-sha256.txt` identifies the helper sources and native support
implementation used for this checkpoint. Actual cargo output is retained in
`evidence/native-tests.log` and `evidence/native-clippy.log`.
