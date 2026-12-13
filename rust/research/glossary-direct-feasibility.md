# Direct original glossary bridge feasibility — 2026-12-12 UTC

Result: **not accepted; experiment remains outside the application**. The normal exact gate fails four of 60 recorded cases. No original source, production library, existing bridge/case, decision, binding or waiver was edited. No check was suppressed, no mismatch accepted, and no manual obligation mapping was added.

## Isolated experiment and reproducibility

Scratch bridge: `/workspace/scratch/glossary-direct-experiment/bridge`. The normal scaffold selects all four original functions from application root `/workspace/Douyinhehe`, unit `src/douyinhehe/glossary.py`: `validate_glossary`, `glossary_path`, `load_glossary`, `save_glossary`. The source SHA256 is `38c2e97fbfc0dfe1c786fa5a73581ff6a964bbb071e9699ba1471c470fa78053`.

The port uses path dependencies on the existing `douyin_domain` and `douyin_storage`; it copies neither implementation nor dependencies. All user-data reads/writes occur below `/workspace/scratch/glossary-direct-experiment/user-data/Douyinhehe`. The experimental bridge, native module and dependencies stay outside the application inventory. The retained port source is evidence text, not a new product crate.

The input-only 60-case corpus exercises validation/type/length/trim-collision/order cases, literal transport marker dictionaries, storage-name boundaries/invalid types, the three original defaults and unknown niche, existing and invalid files, ordered save/read/overwrite sequences, validation-before-path errors, and call-signature errors. Two normal `record --count 0 --messages --inputs ...` runs, each after resetting isolated fixtures, produce byte-identical case files. All 60 inputs are retained in order; no generated or throwing cases were dropped. The recorder reports 33/33 executed original source lines. This line coverage is not a complete input-space or persistence guarantee.

Use the reviewed binary `/workspace/scratch/rust-anything-codec-target/debug/rust-anything`, repository `.venv/bin/python`, `DOUYINHEHE_HOME=/workspace/scratch/glossary-direct-experiment/user-data`, `QT_QPA_PLATFORM=offscreen`, and the existing `/workspace/scratch/rust-target` Cargo target. Before each record/diff/gate, run the retained `prepare.py reset` with the repository Python. The current scratch bridge is the reproducible executable experiment; retained `inputs.jsonl`, original cases, metadata, port text and scripts document it.

## Actual normal gate

`glossary-direct-evidence/gate.json` is the final normal gate. Build, formatting, clippy, native tests, API, original coverage, recording integrity and static/runtime checks pass. **Behavior fails 56/60**; held-out checks do not execute after this failure. Comparison retains exact messages and object order, no float tolerance, zero known differences, zero unchecked messages and zero dropped cases.

The initial scratch unit test had incorrectly expected plain JSON from an explicitly Python-transport-returning helper. Its expected transport envelope was corrected; production behavior and every recorded answer/input remained unchanged. The final normal native-test check passes. This correction does not resolve any of the four behavioral failures.

### Three production-library failures

All three originate in `rust/domain/src/glossary.rs:89`, not in bridge-specific business logic. `rust/desktop/src/operations.rs:496` handles the real `glossary_load` action by directly calling that library with the normal user-data root. The glossary page triggers this action (`rust/desktop/src/pages.rs:838`); successful completion places the returned JSON into the editor (`rust/desktop/src/lib.rs:880`). Consequently, a corrupted glossary or directory at the expected `.json` location reaches these same native errors in the desktop application.

The exact classes/messages below were independently produced twice per engine, with fresh fixtures each time. Both engines are stable on these probes; full messages and scratch paths are in `production-repro.json`.

| Fixture | Unchanged original | Existing native library, through direct bridge |
| --- | --- | --- |
| `{bad}` | `JSONDecodeError: Expecting property name enclosed in double quotes: line 1 column 2 (char 1)` | `JSONDecodeError: key must be a string at line 1 column 2` |
| `Directory.json` is a directory (Linux) | `IsADirectoryError: [Errno 21] Is a directory: '/workspace/scratch/glossary-direct-experiment/user-data/Douyinhehe/glossaries/Directory.json'` | `OSError: Is a directory (os error 21)` |
| File bytes `ff` | `UnicodeDecodeError: 'utf-8' codec can't decode byte 0xff in position 0: invalid start byte` | `OSError: stream did not contain valid UTF-8` |

The source explicitly maps every `read_to_string` error to generic `OSError` and uses serde's JSON parse message with kind `json.decoder.JSONDecodeError`. These error types/messages are visible to the desktop error path. They are production fidelity findings even though the user can recover by repairing the file. Directory diagnostics above are Linux-specific evidence; no Windows diagnostic match is claimed.

### Separate generated binding failure

Calling `glossary_path('a', 'b')` produces original `TypeError: glossary_path() takes 1 positional argument but 2 were given`; the generated PyO3 binding reports `TypeError: glossary_path() takes 1 positional arguments but 2 were given`. The extra `s` is generated binding behavior, outside `port::glossary_path`, which is never entered for this call. Modifying the port or a recorded answer cannot repair this legitimately. Any tool-side diagnostic change needs a separate reviewed tool patch and unchanged-case regeneration; this experiment makes no such patch.

The port accepts transport `Value` arguments to exercise original type checks rather than relying on PyO3's typed-argument rejection. This matters because the reviewed harness otherwise treats `TypeError: argument '...'` binding rejection as equivalent to some original errors. That harness limitation remains a coverage caveat, not permission to manufacture an error or discard input types.

## Stateful and Path-return limits

The normal scaffold supports original `Path` returns (`pypath` → Rust `PathBuf` → real Python `pathlib.Path`). Both original and native successful save returns are `PosixPath` in the observed Linux run.

The recorder's supported post-state channels are mutated args/kwargs and captured stdout; it does not snapshot file contents, directory entries, atomic replacement behavior, failed-write cleanup, or durability. An isolated ordered save→load sequence is observable through subsequent return values only if fixtures are reset before each engine replay. Merely recording a save's Path and replaying against the files left by the original could falsely suggest persistence parity.

This experiment resets fixtures before each replay and includes actual save→load and overwrite→load cases. The separate two-engine filesystem observer also verifies successful saved bytes are identical (`a557f8d56f25b6ea5468cfb1e0f46ae9fdc8e6adc38d868721b6ff546916ef6b`), reload results agree, and no `.tmp` file remains after that successful write. This is bounded positive persistence evidence. It does not prove failed writes, retries, crash atomicity or fsync durability, and cannot replace a missing supported recorder filesystem-state channel.

## Bounded follow-up proposal — no source change yet

1. Add a small native text-file error compatibility helper used by glossary loading. Read bytes first so I/O errors and UTF-8 decode errors remain distinguishable. Map actual OS errors to the correct Python error class/message/path on each supported platform; preserve ordinary read failures and avoid a fixture-specific directory check. Format invalid UTF-8 from its actual start/end/reason, covering invalid start/continuation, truncated sequences, overlong encodings, surrogate encodings and code points beyond Unicode. Match `Path.read_text` universal-newline handling before JSON error positions are calculated.
2. Add Python-compatible JSON diagnostics at the existing native parse boundary. Do not replace every serde error with the one observed message. CPython message families and character positions differ (including strings, commas/colons, trailing data, BOM and Unicode offsets), so use a small independently tested parser/error classifier or a suitable existing reviewed implementation. The source also accepts JSON `NaN`/`Infinity` and lone-surrogate strings where serde's value model differs; explicitly probe these before claiming the entire original JSON boundary. Fixing only the three observed error strings does not establish complete JSON equivalence.
3. Existing related helpers are `domain/src/reports.rs` private `repr` and `storage/src/python_values.rs` private string `quote`/`representation`. They implement Python string representation, but neither is a JSON parser, UTF-8 diagnostic or filesystem error formatter. Storage already depends on domain, so a new domain helper must not create a reverse dependency. A small common domain string-repr helper could be extracted without changing its algorithm if approved; it needs its existing Unicode regressions retained.
4. Add fresh paired original/native fixtures for the three measured production errors and surrounding error families, actual saved bytes/readback and cleanup; preserve the current 60 cases byte-for-byte. Run native domain tests and the existing 1228-case domain gate after any production fix. Separately repair/review the generated extra-argument grammar in the tool, then regenerate the scratch binding without changing original case answers.

This is a proposed follow-up, not an authorization assumption or completed fix. Parent requested source freeze during Windows builds. The experiment provides a precise blocker and production repro; it closes no registry obligation and remains excluded from the main application.
