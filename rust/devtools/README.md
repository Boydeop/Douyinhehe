# Native developer helpers

Native counterparts of the three application-owned `scripts/benchmark_*.py`
helpers and the check wrapper. They do not execute Python, call a live service,
load OCR/ASR models, or touch the application's real data/settings. Each run
creates a unique retained workload directory under its selected output directory;
pre-existing databases/downloads in that directory are never cleared. Only
`results.json` is replaced, atomically.

```sh
cargo run --locked --manifest-path rust/devtools/Cargo.toml --bin benchmark_history_discovery -- --output-dir /tmp/douyin-history
cargo run --locked --manifest-path rust/devtools/Cargo.toml --bin benchmark_overlay_queries -- --output-dir /tmp/douyin-overlay
cargo run --locked --manifest-path rust/devtools/Cargo.toml --bin benchmark_task_resources -- --output-dir /tmp/douyin-task
cargo run --locked --manifest-path rust/devtools/Cargo.toml --bin ci_check -- cargo test --locked --manifest-path rust/domain/Cargo.toml
```

`--output-dir` is optional; without it a retained temporary scratch directory is
created and printed. Result workload names, sample counts, numeric field names,
and their workload sizes follow the originals. Every result is measured afresh;
test fixtures are never used to produce benchmark results.

Measurements deliberately describe the new engine:

- `seconds` uses the native monotonic wall clock. Full/bounded capture launches
  this native helper as its output fixture, emitting 8 MiB on each stream.
- `peak_bytes` is the **sampled process resident working set**, including its
  native libraries and allocator, sampled every 1 ms plus operation endpoints.
  It is not the original Python `tracemalloc` allocation peak, does not include
  child working sets, and may miss a peak shorter than the polling interval.
- Schema requests use the actual native Postiz client, cache and concurrent
  loader with an offline transport and controlled 10 ms/2 ms latency. Counters
  count observed requests and overlap, not predicted values.
- CTA measurements use actual FreeType face-load events and real native cache
  resets, enabled by the opt-in `benchmark-support` API.
- Receipt and project workloads use the actual native desktop controller,
  500-clip editor payload, native worker runtime and egui context. A logical
  heartbeat replaces Qt's event timer. Controlled query/save delays are
  explicitly named in the embedded method metadata and are not disk/network
  performance claims.

The check wrapper accepts a command directly, merges its stdout/stderr, prints
the output and propagates its exit code. Failure annotations keep the final
12,000 Unicode characters in chunks of 4,000, escaping GitHub annotation control
characters. Start failures exit 2. This native wrapper uses the title `Native
check failure`; it does not implicitly prepend a Python interpreter.

`evidence/original-run{1,2}` preserves two actual unchanged-original runs. Native
functional tests compare their result schemas and stable workload counts, then
execute all three native CLIs and the check wrapper. Clock values, allocator
memory, platform-specific JSON size, cache signals and heartbeat counts are
measurements of their respective engines; these tests do not claim a byte-exact
timing/memory or Qt/egui replay gate. Whole-app lift and registry acceptance remain
coordinator work.

The helper-only additions are `memory-stats` 1.2.0 (MIT OR Apache-2.0;
https://github.com/Arc-blroth/memory-stats) and `os_pipe` 1.2.4 (MIT;
https://github.com/oconnor663/os_pipe.rs). Their locked registry source defines
the OS working-set measurement and shared child-output pipe used here. Neither
dependency is added to the production application crate.

See [EVIDENCE.md](EVIDENCE.md) for the final bounded checkpoint and retained
unchanged-original/native runs.
