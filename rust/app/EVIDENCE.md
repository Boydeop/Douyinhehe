# Native entry checkpoint

On the rewrite branch, against unchanged reference `80ede5664f4b3b0d37368019853272dd572626df`:

- Native app debug build and `cargo check` passed; `cargo clippy --all-targets -- -D warnings` passed; all three native CLI unit tests passed.
- App replay passed **4/4 exact**, **0/4 original fallback**: version, help, dependency self-test and unknown-option error. Cases were not edited. [Replay](../app-cases/replay-report.md).
- [67 additional original-vs-native CLI probes](evidence/cli-probes.json) passed exactly after fixing the `--=x` ambiguity error. They cover flag priorities, abbreviations, help, explicit-value errors, Unicode/control characters and unknown flags. This is a finite CLI probe set, not a full argument-space equivalence claim.
- `--render-self-test` succeeded using native FFmpeg synthesis, masked render, trimmed edited preview, FFprobe dimensions/duration and actual output-size validation.
- `--ui-smoke-test` invoked the native desktop controller/layout smoke; real window screenshots are separately available through `UI_AUDIT_SCREENSHOTS` with that flag. Desktop/Windows/audio/model acceptance remains separate.
- Normal `--version` created an empty fallback log. `RUST_ANYTHING_UNIT_DOMAIN=original` and `RUST_ANYTHING_MODE=old` each produced one fallback and the original version output. The generated migration switches remain until lift.
- `ldd` of the native debug executable showed libc, libm, libgcc and libz, with no Python shared-library dependency. The comparison crate remains a temporary generated dependency, not an original application runtime call.

The normal `app wire` gate for `domain-rs` passed **1141/1141 exact** plus fresh cases with the repository `.venv/bin` first on PATH. The first attempt used system Python and failed two exception class imports; correcting the interpreter fixed it without changing code, cases, metadata roots, tolerances or verdict settings. Domain's adapter gate does not establish GUI/CLI parity itself.

Product releases require `--features native-models`; model-free builds are development only and release compilation rejects them. Native OCR/ASR build, bundled model/runtime acceptance, GUI behavior/Windows/hardware playback acceptance, original obligation registry and full-app lift remain open. Original Python reference and migration fallback remain intact. No cutover, waiver, attestation, hand binding or recording edit is made here.
