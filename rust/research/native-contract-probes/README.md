# Independent review probes

Review-only artifacts, not production modules or rust-anything case replacements. The originals are unchanged. Probes use local fake HTTP/tools and isolated scratch files; no remote posting/model download occurs.

Run Python scripts from the repository root using `.venv/bin/python`. `native_contract_probe.py` prints only mismatches; an empty `domain-current-differences.jsonl` is the final passing rerun. `exponent_review.py` prints both original and native outcomes. CLI scripts inspect a marker from a fake ffmpeg and compare the failed-action order under an isolated PATH.

Build the standalone Rust probe with `cargo run --manifest-path rust/research/native-contract-probes/Cargo.toml`; the default mode simulates an accepted-receipt DB failure, while `-- media` runs real FFmpeg source/existing-target/cancel protection checks. It uses only public production APIs. Its `media` mode creates disposable files under `/tmp/native-review-probe/media`, which the original protection script then uses. The source `.mp4` in the default mode is a fake fixture because HTTP transport is simulated.

`*.before.*` files retain the actual pre-fix regression output. Later retest evidence must not erase those reproductions. These files do not replace platform/model/GUI acceptance or original recorded gates.

The ASR model config regression was independently retested after rebuild: exit 1 with the original ValueError rather than exit 101 panic. See `asr-model-config.after.jsonl`.

`submission-native.after.json` records the independently verified receipt-preservation fix. `f2_worker_review.py` uses the same fake upstream executable behind the unchanged original adapter and actual native worker; `f2-worker-review.json` retains nine fresh matching scenarios.

`f2_bracket_review.py` independently reruns 696 URL validation combinations through the unchanged original function and actual native CLI. `f2-bracket-review.before.json` preserves 54 NFKC diagnostic mismatches; `f2-bracket-review.after.json` records all 696 matching after the owner fix.
