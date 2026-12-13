# Cutover entrypoint audit — 2026-12-12

Status: **read-only inventory and deferred implementation tasks**. Audited local
rewrite commit `3625424` and local `main` ref
`80ede5664f4b3b0d37368019853272dd572626df`. This report does not assert that CI 362
or its Windows ZIP passed, authorize publication, modify a launcher/workflow,
waive/bind registry items, or mark the rewrite complete.

Scope: root launch/install metadata; all six application-owned `scripts/`
helpers; eight workflows; current README/build/OCR/architecture/release docs;
native app front door, portable builder and developer-helper binaries. Searches
of the native desktop/media/runtime/integration/storage/worker sources found no
additional application-Python execution route beyond the generated app fallback.
Python-compatible conversion functions/comments are not Python launchers.

## Default launch and developer commands still requiring a switch

| Current entry / exact source | Observed default | Required Rust switch after acceptance |
| --- | --- | --- |
| `launcher.py:1` | Imports `douyinhehe.__main__.main`; PyInstaller/Nuitka app bootstrap. | Remove it from every production build/launch route. Preserve it only as an explicitly identified original reference. A Python wrapper that merely starts Rust would still make the default require Python. |
| `src/douyinhehe/__main__.py:71` and its module guard, `src/douyinhehe/app.py:1036` | `python -m douyinhehe` parses flags and calls the PySide6 `launch()` function, Python self-tests, OCR and downloader diagnostics. | Make native `rust/app` the documented/default application; preserve original module execution only for reference comparisons. Keep the existing CLI flags/priority/error behavior in the native entry. |
| `pyproject.toml:1–29` | Setuptools builds a Python distribution; `pip install -e ".[all,dev]"` installs the original app/dependencies and the public console command `douyinhehe = douyinhehe.__main__:main`. | Retire/rescope the root Python application installer/console entry as reference-only. Preserve the public `douyinhehe` command with a native executable/alias if that installed interface remains supported; do not leave it silently pointing at Python while the README says native. Provide one canonical native source-build and portable-install route. Preserve reference imports/bytes until all original comparisons are finished. |
| `scripts/build_windows.ps1:1–6` | Installs the Python app and invokes PyInstaller on `launcher.py`. Output: `dist/DouyinhehePro/DouyinhehePro.exe`. | Replace the default build command with the checked native `rust/packaging/build_windows.ps1` route, or make the old path a thin PowerShell forwarder to that native builder. An explicitly named original/reference build can remain; the ordinary build path must not freeze the original app. |
| `scripts/f2_worker.py` | Application-owned Python URL/mode validation, upstream invocation and bounded manifest publication. Legacy Windows workflow freezes it as `DouyinF2Worker.exe`. | Use `rust/f2-worker`'s Rust `DouyinF2Worker` and keep `F2Engine` as its separately packaged upstream provider. Do not package the original worker protocol as the native worker. |
| `scripts/benchmark_history_discovery.py` | Python discovery/source/count benchmark, including Python Store and F2 worker. | Default developer command: `cargo run --locked --manifest-path rust/devtools/Cargo.toml --bin benchmark_history_discovery -- --output-dir <scratch>`. |
| `scripts/benchmark_overlay_queries.py` | Python/Qt schema/cache/layout/receipt benchmark. | Default developer command: same manifest, `--bin benchmark_overlay_queries -- --output-dir <scratch>`. |
| `scripts/benchmark_task_resources.py` | Python subprocess/Qt worker/schema/project benchmark. | Default developer command: same manifest, `--bin benchmark_task_resources -- --output-dir <scratch>`. |
| `scripts/ci_check.py` | Prepends the current Python executable to supplied arguments, captures output and annotates failures. | Use native `rust/devtools` `ci_check` with a complete command, or the existing checked Bash/PowerShell native wrappers. **Do not mechanically replace `python scripts/ci_check.py -m pytest` with `ci_check -m pytest`:** the native wrapper executes its first argument directly. Reference checks would use an explicit reference Python command; native checks execute cargo/binaries. |

All three native benchmarks already expose optional `--output-dir`, actual
native workloads and result files. Their methods intentionally identify RSS and
egui measurements; they are not numerically interchangeable with old Python
tracemalloc/Qt results. Original benchmark scripts can remain reference-only,
not the default developer route or a runtime dependency.

There is currently no root `Cargo.toml`: native developer instructions must use
the existing `--manifest-path rust/app/Cargo.toml` / `rust/devtools/Cargo.toml`
forms, or add a deliberate native root launcher. A workspace reorganization is
not necessary merely to change the default, and would affect many locked/gated
independent crates.

## Native front door is normally Rust, but is not lifted

`rust/app/src/main.rs` normally dispatches ROOT to
`rust/app/src/units/domain.rs` → `native::dispatch()` → the native services/UI.
Normal launch and native error parsing do not import the original application.
However, these migration routes remain reachable:

- `RUST_ANYTHING_MODE=old` bypasses native dispatch.
- `RUST_ANYTHING_UNIT_DOMAIN=original` makes the generated unit dispatcher
  decline ROOT; other declined/unparsed front-door cases also reach fallback.
- `rust/app/src/original.rs:10` still names `sh` and the absolute
  `/workspace/Douyinhehe/rust/reference/cli_oracle.sh`; that script executes
  the reference `.venv/bin/python -m douyinhehe`.
- `rust/app/Cargo.toml` still registers the comparison-only `domain-rs`
  dependency; `units/domain.rs`, `units/mod.rs` and
  `rust/app/rust-anything.json` retain generated migration wiring.

Keep those controls until the approved full-app gates/lift permit their removal.
Then complete the normal `app lift` process, remove original-app fallback and
temporary comparison glue from the product, and rerun CLI/GUI/package checks.
Do not claim final cutover by merely clearing the environment in the packaging
smoke test. Verify no original application is reachable even when old migration
variables are present and the checkout/reference/Python are unavailable.

Production release builds must retain `--features native-models`; the app's
`compile_error!` rejects a model-free release. A development `cargo run` without
that feature is deliberately not a feature-complete product. A full development
launch also needs native OpenCV/ORT, CT2 bridge, math runtime, tools/model/font
assets; the existing native builder/media docs specify those dependencies.

## Main/release workflows currently choose different products

| Workflow | Current trigger/product | Deferred change |
| --- | --- | --- |
| `.github/workflows/windows-build.yml` | Push `main` and `release/v*`, all PRs, manual. Calls `scripts/build_windows.ps1`, freezes the **application-owned** Python F2 worker, emits `DouyinhehePro-Windows-x64.zip`. It can publish a prerelease on a release-branch push and has `contents: write`. | Promote the accepted native builder/product into the canonical Windows build/release route. Do not leave this old publisher able to produce the Python app under the canonical download name after cutover. Archive/rename an original-reference build if retained. Preserve checked commands, inventory, hash/ZIP verification and same-commit smoke evidence. |
| `.github/workflows/rust-windows-build.yml` | Push only `rewrite/rust-feature-parity`; PR path filters `rust/**`/itself; manual. Native ZIP `dist/rust-windows/DouyinhehePro-Rust-Windows-x64-rc.zip`; artifact `DouyinhehePro-Rust-Windows-x64-engineering-<run>`. Read-only token, **no release publication job**. | Add intended `main`/release trigger coverage or use this builder from the canonical workflow. Decide the stable artifact/ZIP/folder names and update all links together; preserve clear RC scope until actual acceptance. Release publication is a separate protected action, not a consequence of changing a link or enabling `main`. |
| `.github/workflows/ci.yml` | Push `main`, PRs/manual; installs `.[dev,gui]`; Python compile/Ruff/MyPy/pytest plus Qt smoke through `scripts/ci_check.py`. | Keep its original checks explicitly labeled reference coverage while needed. Native cargo/desktop/helper checks must become the primary candidate checks; a green Python job does not validate Rust. Do not simply delete reference tests or substitute a zero-test cargo command. |
| `.github/workflows/rust-core.yml` | Push only rewrite branch, PR `rust/**`/workflow filters, manual. Real native core contracts on Ubuntu/Windows. | Promote relevant main/release coverage and retain actual test execution. |
| `.github/workflows/rust-parity.yml` | Push only rewrite branch; PR rust/workflow filter; manual. Runtime/player/devtools native checks. | Promote relevant main coverage; developer-helper tests already exist here and should remain active after cutover. |
| `.github/workflows/rust-asr-math.yml` | Push only rewrite branch; PR math/workflow filter; manual. Native math builds/assets and exact independent original/native cases. | Continue as an explicitly identified original-reference acceptance job; add main coverage and preserve its strict reference/asset pins. |
| `.github/workflows/rust-asr-parity.yml` | Rewrite push with dependency/reference path filters; manual; **no PR trigger** currently. | Ensure required main/release and candidate-ref coverage; decide PR execution explicitly. Keep original-input/native-backend/SRT comparisons rather than treating math-only acceptance as full ASR acceptance. |
| `.github/workflows/rust-ocr-parity.yml` | Rewrite push with dependency/reference path filters; manual; **no PR trigger** currently. | Ensure required main/release and candidate-ref coverage; preserve exact OCR/font/model checks and uploaded evidence. |

After a merge into `main`, merely having the native workflow files present does
not make their rewrite-only **push** triggers run. Conversely, the legacy Python
Windows job already runs there. Update branch/path coverage in the cutover
change, not as an assumption after merging.

The native workflow path filters, especially the packaging job, currently exclude root launcher/installer metadata,
`scripts/build_windows.ps1`, README and copied release documents. Include all
production build/launch inputs that remain relevant, or deliberately run the
canonical release build without restrictive path filters. `LICENSE` and
`docs/THIRD_PARTY.md`, `docs/OCR_OFFLINE.md`, `docs/PRODUCTION_GATE_V3_8.md` are
copied into the native ZIP and can change its contents without a `rust/**`
change. Release-only metadata/tag changes also need a same-commit build policy.

Inspect actual branch-protection required check names before renaming/removing
workflows; this local audit did not read GitHub branch-protection settings.
Path-skipped required workflows must not leave an otherwise valid PR waiting
forever for a status that never appears. Keep build-cache reuse separate from
acceptance: cache hits never replace the current tests/extracted-ZIP checks.

## Current instructions and copied documents to update

| File/lines | Required documentation action |
| --- | --- |
| `README.md:128–147` | Replace the Python-venv/pip/module quickstart, old workflow link and old local builder with the accepted native development/build/portable path. State build-time tool prerequisites separately from runtime requirements. Use `pwsh` 7.4+ for the native script, not the old generic Windows PowerShell command. |
| `README.md:173–175` | Default test instruction must identify native manifests/CI; retain Python pytest as explicitly original-reference validation. Preserve the compatible data root. |
| `README.md:139`, `184–194` | Align workflow/artifact/ZIP/root-folder names with the actual accepted native artifact. Label v2/v3 historical releases; do not imply an old PyInstaller ZIP contains the new Rust app. Keep all self-test/doctor flags and disclose Python-containing third-party engines. |
| `docs/OCR_OFFLINE.md:5–21` | Replace PyInstaller/PIL/module-install defaults with native inference/model/runtime staging and native self-test. Current native OCR files are `models/ocr/{PP-OCRv6_det_small.onnx,ch_ppocr_mobile_v2.0_cls_mobile.onnx,PP-OCRv6_rec_small.onnx}`; ORT is staged under `bin`. Do not advertise Whisper weights as bundled: only `models/asr/silero_vad_v6.onnx` is bundled currently. |
| `docs/ARCHITECTURE.md:3–15` | Replace active PySide6/Pillow/google-genai/PyInstaller implementation claims with the native egui/domain/runtime/media/integration structure. Correct the obsolete “7 tabs” description to the actual nine preserved pages. Preserve permission/service/data boundaries. |
| `docs/PRODUCTION_GATE_V3_8.md:21–30`, installation/recovery section | Replace primary Python/Qt/PyInstaller quality/build gates and old artifact paths with accepted native gates/layout. Keep actual Windows/hardware/live-service/redistribution/rollback requirements; a null-audio engineering smoke is not audible-device acceptance. The document is copied into both current bundles. |
| `docs/THIRD_PARTY.md` | Describe actual native Cargo/FreeType/Rustybuzz/OpenCV/IPP/ORT/CT2/OpenBLAS/model/font notices and the **native worker + upstream `F2Engine`** split. Current text still calls F2 the Python `DouyinF2Worker` and foregrounds the old GUI package dependencies. Preserve notices that still apply to upstream providers/reference artifacts; do not claim the entire ZIP contains no Python. |
| `docs/RELEASE_NOTES.md:1–24`, `docs/ROADMAP.md:3` | Add dated native-cutover/version/build facts only when true; current quality gate still describes Python/frozen EXE and roadmap still marks Python/PySide6 as the active baseline. Preserve historical release sections. |
| `docs/VIDEO_EDITOR_WORKSPACE.md` | Clearly label old Qt/PyInstaller implementation as historical or update current player/build instructions. Its “same trim and masks to all clips” constraint is already obsolete against the preserved per-clip behavior; do not use it as a target regression. Keep the real multi-clip/playback/audio/manual acceptance workflow. |
| `docs/STUDIO_V3.md`, `docs/V2_NOTES.md`, `docs/RELEASE_NOTES_OCR.md`, `docs/SKILLS.md` | Retain dated history but distinguish it from current build/runtime guidance. Qt widgets, bundled Python RapidOCR, PyInstaller archive inspection and optional google-genai SDK wording must not be presented as current Rust runtime requirements. |
| `docs/AUDIT_B6669C4_COMPLETION.md:32`, `docs/AUDIT_64A5716_COMPLETION.md:18`, `docs/AUDIT_6D9164B_COMPLETION.md:26` | Label the published Python benchmark commands/results as **original reference** and link the native equivalents in `rust/devtools/README.md`. Never replace just the command and leave Python/Qt/tracemalloc timings presented as Rust measurements. |
| `docs/AUDIT_FULL_2026_11_16.md:45–52`, `docs/AUDIT_COMPLETION.md`, `docs/STUDIO_3_6_UX_AUDIT.md`, `docs/AUDIT_V3_7_2026_11_11.md`, `docs/INTEGRATION_AUDIT_2026_11.md` | Preserve dated Python/PyInstaller evidence, with a current-native pointer where these documents are linked as instructions. Do not retrospectively rewrite prior acceptance facts. |
| `rust/app/README.md`, `rust/packaging/build_windows.ps1` generated `RUST_BUILD_SCOPE.txt`/manifest scope, `rust/MAP.md`/`HANDOFF.md` | Update migration/open-scope wording only after the relevant actual gate/lift passes. Current native script copies the old public docs verbatim; a Rust executable does not automatically correct its bundled instructions. |

## Version, names and publication

- Original public version: `src/douyinhehe/__init__.py` is `3.8.1rc1`;
  `pyproject.toml` derives its version there. Native CLI
  `rust/app/src/native.rs:9` intentionally returns that same string.
- Native Cargo app/worker package versions are SemVer `3.8.1-rc.1`; native
  packaging still hard-codes `3.8.1rc1` in scope/components/BUILD_MANIFEST.
  Internal desktop crate `4.0.0` is not evidence that product version 4 shipped.
  Select one public version policy and test the explicit PEP440/SemVer mapping;
  do not accidentally publish Cargo's internal version as a different product.
- Source binary is `douyinhehepro[.exe]`; native packaging renames it
  `DouyinhehePro.exe`. Existing installed console name is `douyinhehe`.
  Preserve/document both compatibility and canonical names deliberately.
- Old release job derives a tag from `release/v*` but accepts only
  `^v[0-9]+\.[0-9]+\.[0-9]+$` and always uses `--prerelease`.
  `release/v3.8.1-rc.1` would fail that validation; a plain `v3.8.1` tag would
  not equal the current `3.8.1rc1` application version. Resolve this before a
  release, without manufacturing a stable/public acceptance claim.
- Old publisher uses `docs/RELEASE_NOTES.md`, attaches the old ZIP/checksum and
  attempts repository-topic changes including `pyside6`. Native workflow is
  artifact-only. Any promoted publisher must attach the **accepted native
  same-commit** artifact, matching inventory/version/checksum and appropriate
  notes; do not rebuild or attach a different untested binary. Publication and
  repository metadata changes are separate from merging source into `main`.

## Allowed Python that is not a remaining application port

ADR-002 explicitly permits upstream F2/yt-dlp's embedded Python. Native
`rust/packaging/build_windows.ps1` freezes only upstream F2 into `F2Engine.exe`
via `f2_provider_entry.py`, rejects leaked `src/douyinhehe` imports and stages
the Rust `DouyinF2Worker`. The approved upstream bootstrap/build environment
should not be replaced with the original application worker.

Python reference comparisons under `rust/reference`, math/media CI probes,
original tests and the build-time Pillow layout oracle are migration/QA tools.
The native builder's wheel extraction supplies native libraries/models; that
does not make their Python modules an application runtime. Keep these roles
explicit and preserve source pins/notices. Their presence is not a reason to
waive an application-Python fallback or to remove needed provider behavior.

## Ordered deferred cutover and rollback tasks

1. Obtain actual native ZIP acceptance for the intended commit and inspect its
   extracted clean-PATH evidence, inventory, native/default discovery, models,
   player/UI and remaining declared acceptance scope. Finish the complete
   migration gates, fresh reviews, original obligation checks and normal
   `app lift`; ZIP success alone does not close those distinct gates.
2. Preserve the old accepted commit/tag, Python reference bytes/import context,
   old ZIP/checksum/manifest and the current native candidate evidence. Do not
   rewrite comparison recordings, invent registry bindings or delete reference
   behavior to enable a default switch.
3. Prepare one reviewable cutover change covering root/default launch/install,
   compatible native command names, local build, canonical workflow/triggers,
   artifact/release names and current user/bundled docs. Validate it with native
   tests, CLI replay/argument cases and the actual rebuilt/extracted package.
4. Preserve optional model/provider/error behavior and the accepted data paths,
   project/CSV/SRT/receipt/credential formats. Test upgrade and rollback with
   **copies** of compatible data. Close apps before switching; never run old/new
   workers against the same live database during a rollback exercise.
5. Back up user data consistently (including SQLite/WAL state and referenced
   immutable assets) before a real switch. Keep the old portable installation
   in a separate folder; do not overwrite it or user media. Roll back by closing
   the candidate and using the saved old artifact/data copy, not by relying on
   a Python fallback left inside the final Rust product.
6. Change protected main defaults only after the required checks/acceptance
   are actually satisfied. Verify the first **main** push exercises native
   workflows; confirm links and downloaded ZIP correspond to that commit.
   Stable/public publication, real account actions, hardware voice/audio and
   any still-open external acceptance remain separately evidenced decisions.

No implementation or registry operation was performed by this audit.
