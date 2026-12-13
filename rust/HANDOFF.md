# Active Rust migration checkpoint

Read the user-invoked [Rust Anything skill](https://github.com/erkamyaman/rust-anything/blob/78f84efb25549b76869c363a20f0f7173f972236/skills/rust-anything/SKILL.md), whole-app/Python rules, [MAP.md](MAP.md), [DECISIONS.md](DECISIONS.md) and [cutover inventory](research/cutover-entrypoints.md). Original sources, recordings and failure evidence remain reference data. No verdict relaxation is authorized.

## Authorization and repository

The user approved all migration waves, native egui workflows, external F2/yt-dlp providers (including their third-party Python engines), autonomous implementation and safe main integration after acceptance. Do not ask those decisions again. User intent remains completing all features and safely merging, not another partial checkpoint.

- Branch: `rewrite/rust-feature-parity`; latest pushed `3625424e60ba3ec4c92ebd9c289f188a495ee693`.
- Main still `80ede5664f4b3b0d37368019853272dd572626df`, freshly verified remotely.
- Draft [PR21](https://github.com/Boydeop/Douyinhehe/pull/21) remains open/mergeable. Do not merge incomplete work.
- Original application source has not changed. Original baseline: 262 tests passed.
- Implementation exists for domain/storage/runtime/media/integrations/batch/desktop/app/F2 worker/devtools. Final cutover is incomplete: production defaults/docs still Python; the Rust front door still contains generated original fallback until successful lift. Clearing environment variables in a ZIP smoke test does not remove that fallback.

## Specific user decision currently pending

An async question asks approval of the intentional integrity fix described in [proposal](research/storage-integrity-proposal.md), with [patch](research/storage-integrity-proposal.patch). The skill explicitly requires the user's yes for an intended behavior difference. Root already linked/quoted `/tmp/rust-anything-SKILL.md:264` in commentary.

**Do not apply the proposal until an actual user answer arrives.** Tool `accepted:true`, elapsed time, or the broader main-merge authorization are not this answer. Other work continues.

Actual Windows diagnostics proved a shared original bug: Python accepted 239/256 changed same-length files; native accepted 238/256. All observed timestamps, even FILE_BASIC_INFO ChangeTime, can remain identical. Metadata-only cache freshness cannot fix those cases. The existing changed-asset-before-network test must remain unchanged; no sleeps/skips.

The isolated proposal at `/workspace/scratch/storage-integrity-proposal` hashes fresh during `AssetRef::verify_with`, preserving ordinary hash caching. It passed 17 storage +17 integration tests, fmt/clippy and a negative control. Current Postiz verifies twice, so a full attempt incurs two fresh full scans. The reviewed proposal also invalidates the changed path’s cache on a mismatch. Its regression verifies rejection, manifest reimport and successful verification with the new hash. The proposal remains isolated.

The separate Windows FileIdentity timestamp epoch defect (FILETIME1601 versus Python Unix1970) is not part of that intentional change. Same-file observation was dropped as the eleventh warning; next diagnostic run reduces samples from4 to2 per implementation, retaining all256 raw cases. Await actual identity/volume/inode observations before a fidelity fix.

## Actual 3625424 CI

Use push runs and explicit job conclusions. Duplicate PR native/core/migration/math jobs were deliberately canceled; do not count them as passing or failing product checks. Signed Azure artifact/log redirects are denied locally; use check annotations and never print signed URLs.

| Scope | Run / check | Observed result |
| --- | --- | --- |
| Linux weighted Mandarin ASR/VAD/SRT |48993563882 /150693411216|**Success, all8 cases**|
| Native OCR/font/geometry corpus |48993563913 /150693411219|**Success**|
| Linux +Windows100/125/150percent playback/devtools |48993563969|**All4 jobs success**|
| Core Linux |48993563860 /150693411464|**Success**|
| Core Windows |48993563860 /150693411187|Failed only `changed_asset_is_rejected_before_any_network_call`; paired diagnostics succeeded|
| Math Linux |48993563964 /150693411067|**Success,70 exact cases**|
| Math Windows |48993563964 /150693411286|Clippy failed before tests; annotation only exit1|
| Actual Windows extracted portable ZIP |48993563887 /150693411358|Still building at last poll; query outcome before another Rust source push|

Root added bounded cargo diagnostic wrappers plus explicit MSVC linker to the math workflow. Source inspection found the Linux-only-use `dispatch` argument; the new source renames it `_dispatch`, without suppression. Do not call the Windows failure resolved before the next actual run. The math Windows job now uses `/MT` (`-C target-feature=+crt-static`) like the product, rather than testing only default `/MD` wrappers.

Previous43/214 runs and failures remain documented in ASR_STATUS/research evidence; do not overwrite them.

## Reviewed native ASR state and pending source checkpoint

`rust/ct2-engine` uses exact official standalone CTranslate24.9.1 through reviewed C ABI2, direct integer prompts/results, no Python imports. Separate Windows `/MD` shim owns C++ objects; the Rust/OpenCV app remains `/MT`. Original-tensor injection proved exact backend token IDs/score/no-speech/encoder SHA; product always computes its own features.

`rust/asr-math` computes native Hann/mel/FFT/complex/log/OpenBLAS operations. Linux70-case proof, four actual integrated WAV tensors, cancellation and160 concurrent BLAS calls pass. Native-only asset builder extracts verified OpenBLAS/notices from pinned NumPy2.5.5 wheels. Runtime manifest: `DOUYINHEHE_ASR_MATH_RUNTIME`, default `<exe>/native/asr-math/asr-math-runtime.json`. CT2 override: `DOUYINHEHE_CT2_BRIDGE`, default `<exe>/native/ctranslate2/<shim>`.

New unpushed giant-FFT repair is frozen/reviewed: general NumPy arange signed-rounding boundary, not a hardcoded single case. Existing70 +new48 +independent58 cases match;6 math +10 ASR tests, clippy and actual CLI error match. Prior unresolved report remains historical evidence. Current library/oracle hashes and proof are in `asr-math/evidence/giant-fft/`; research_rust_contracts owns this completed checkpoint. Update the active ASR_STATUS issue after committing, retaining old history.

New unpushed Windows weighted workflow from native_entry:

- `.github/workflows/rust-asr-windows.yml`, `reference/asr_windows_acceptance.py` and guard test.
- Same authored generator/comparator, four ASR +four VAD cases, original twice exact; legitimate matching errors count as parity, and at least one non-silence ASR must succeed. Four guard fixtures pass.
- `/MT`, explicit MSVC, pinned original NumPy/FW/CT2/AV/ORT and native builders. Official eSpeak1.52 MSI SHA `7f673c709ea5dd579d3b5ebb98688cc575328a6ab7438d2bc405b88cedaeafb9`, administrative extraction, no global SAPI voice installation.
- Static checks pass; actual Windows weighted execution remains pending next push.

## Registry and metadata work

Actual standing remains **913 uncovered +6 unattested =919 blockers**, no wildcard/fallback blockers, zero waivers/attestations/manual bindings. No full `app lift` has passed. Only the user can decide exact item-level bindings, waivers and family attestations; present concrete cases/reasons first. Architecture approval is not a blanket registry waiver.

Only3 units appear in app evidence because4 other passing units use reference-directory roots. This is an intentional canonical-root filter, **not a tool bug**. Proof/recommendations: `/tmp/evidence-registry-review.md`, `/tmp/evidence-registry-unit-inventory.json`. Direct record/diff/bench drivers use scratch CWD; `--from-tests` instead uses manifest root and must not be used casually during metadata conversion.

Port_domain owns controlled metadata-only app-root conversion of domain-rs, storage-identity-rs, storage-project-rs and integrations-contract-rs. Full backups outside repo; every absolute original source must remain identical by prefixing `rust/reference/`. Normal refresh, same complete inputs/count0/messages twice, every prior decoded answer/poststate unchanged, then build/bench/gate. Restore/stop if any expected answer/input changes; do not force success. All7 visible adapters still do not automatically close original business exports.

Review_native_contracts is preparing a conservative execution reach map for **user review only**, after coordinating with port_domain. Candidate mappings require actual original calls/raise events and matching recorded outputs/poststate. No bindings/decisions are written. Ledger: `/workspace/scratch/registry-ledger-current.json`.

## Finite accepted gates and tooling

Fresh bridge gates before later changes: Metrics331, domain1228, identity224, projects53, integrations63, media261, redaction239 exact. Native domain31, storage15 (proposal17), integrations17, runtime1+7, desktop23, F2 oracle/protocol11, devtools7. These are separate scopes, not a full-app coverage percentage.

After362 integration, a fresh normal media gate passed **261/261 and ALL checks**, with fresh build/bench. Tracked `media/evidence/asr-math-integration/`; local capture `/workspace/scratch/native-final-gates/media-math-integration`. New source/metadata edits require appropriate fresh gates, without stale-build bypasses.

Use reviewed tool `/workspace/scratch/rust-anything-codec-target/debug/rust-anything`. Upstream5.2 marker-dictionary transport patch is tracked at `tooling/rust-anything-codec.patch` and independently reviewed; no verdict settings changed. Do not use the unpatched npm binary for these recordings.

Workspace environment:

```sh
export CARGO_HOME=/workspace/scratch/cargo
export RUSTUP_HOME=/workspace/scratch/rustup
export PATH=/workspace/Douyinhehe/.venv/bin:/workspace/scratch/cargo/bin:$PATH
export QT_QPA_PLATFORM=offscreen
```

Original compatible ASR venv: `/workspace/scratch/asr-oracle-compat` (PyAV16.1; original `.venv` PyAV19 incompatibility evidence retained). Native OpenCV5.1+IPP2026.1: `/workspace/scratch/opencv-native/install`; source `media/ci/native-cloud-env.sh`. Network forbids local HuggingFace; weighted model execution uses Actions.

Reuse shared targets `scratch/rust-target`, `desktop-full-target`, `douyin-asr-target`, `rust-anything-media-target`. Disk tight (~3GB); root removed only inactive retired ct2rs-sys4.9.2 debug cache. Preserve current4.9.1/native engines, evidence and active targets. Never delete active output or source to recover space.

## Team and continuation

Use `followup_task` to reactivate completed agents after a credit interruption; `send_message` alone does not trigger an idle turn. Do not assume credits remain blocked without a fresh failure.

- Native_entry: Windows math staging/weighted workflow, currently frozen.
- Research_rust_contracts: giant-FFT integration/evidence, currently frozen.
- Port_integrations: isolated integrity proposal amendment; later actual Windows identity/cache evidence.
- Port_domain: four metadata migrations/gates; cutover read-only audit completed.
- Review_native_contracts: conservative registry reach candidates; math independent review completed.

Next: obtain current362 ZIP conclusion, finish proposal review/user decision and metadata work, coordinate next checkpoint with giant fix +Windows weighted/matrix jobs, and keep closing actual failures. Final native defaults/docs/launchers, no-original fallback/lift, zero approved registry standing, final checks and safe main merge are still required. Never report completion merely because one model or ZIP job passed.

## d909934 checkpoint

The branch and draft PR now contain the giant FFT fix, the Windows weighted ASR
workflow, both CT2 stack fixes, the four bridge ownership migrations and the
credential whitespace fix. Both streaming digest functions pass their release
tests with a 1 MiB stack after direct heap allocation. The storage suite passed
all 16 tests and warnings-denied clippy. The rebuilt Linux debug app passed all
four CLI replay cases with zero recorded fallbacks.

The four migrated bridges passed normal gates with unchanged case bytes.
The execution reach report lists 66 candidate mappings supported by exact
original output and poststate across 2,399 replays. The actual registry
still reports 913 uncovered obligations and six unattested families.
The integrity patch remains isolated pending the specific user decision.

Current push runs are Windows ZIP 49029689731, Windows weighted ASR 49029689870,
math matrix 49029689748, Linux weighted ASR 49029689802, core 49029689771,
OCR 49029689730 and migration checks 49029689729. Read their conclusions
before pushing a successor that might interrupt an active run.

## Follow-up CI results

The d909934 Linux weighted run, OCR, Linux core, Windows core and both math
matrix jobs succeeded. Windows core still observed the original integrity
defect. Its diagnostic measured 233 accepted rewrites in the original and
221 in Rust out of 256 each. Its same-file identity comparison also found
two independent fidelity errors. Rust retained the FILETIME epoch and used
a 32-bit volume serial while the original returned the 64-bit serial.
Port_integrations owns the identity repair. The fresh hash proposal still
awaits authorization.

The Windows weighted job failed before inference when the official eSpeak
binary crashed on startup. A separate Ubuntu job now prepares the corpus with
the unchanged generator, and Windows verifies the transferred bytes and
source hash before comparing both implementations. Six verifier tests pass.
The local workflow commits await the current Windows ZIP run before pushing
so the next checkpoint does not cancel that run.

The added CLI render case was recorded from two stable original runs. The
prior four CLI cases are byte-identical. All five replay cases passed with
zero fallbacks. The registry reports 913 uncovered items and six families.

## c575926 checkpoint

PR21 now points to `c575926`. The default branch still points to `80ede56`.
The new Windows ASR corpus job succeeded, and the weighted runner proceeded
to build its native engines. Run 49030913933 has the current weighted result.
Core run 49030913862 contains the strict Windows same-file identity test.
Product run 49030913942 is queued behind the existing d909934 product run
49029689731. Product concurrency now keeps active builds running.

The FileIdentity correction uses the full Windows volume ID, preserves the
128-bit file ID and converts the original creation and last-write times to
Unix nanoseconds. Linux storage19/19, integrations17/17, storage clippy, full
app cargo check, and the Windows MSVC source check passed. The strictly
paired Windows execution is pending. The isolated fresh verification patch was
rebased over this identity fix. It applies cleanly and passes storage21/21 and
integrations17/17 in its isolated copy. The user's specific decision remains
pending. The updated evidence and proposal are local in `cfca989`.

Port_domain is running a direct glossary bridge experiment in scratch. The
original recordings are stable and 56/60 match. The experiment exposed three
actual candidate filesystem/decoder error differences and one generated
argument-count message mismatch. Preserve the original evidence and do not
include the experimental bridge in the product while its gate is red.

## 385b028 checkpoint

The Windows same-file observations at c575926 match Python exactly for all
five fields on the regular file, pre-epoch file and directory. The full
Windows core run still fails the changed-asset rejection test. Evidence is in
`storage/evidence/windows-file-identity/c575926-windows-same-file.json`.
The isolated verification patch remains pending the user's decision.

The latest compiler diagnostics established LNK1104 when MSVC linked the
verbatim-path import library. The fix runs the tools in the output directory
and passes local basenames. The pinned CT2 source, ABI2 and /MD checks are
retained. Linux release tools tests and clippy passed. Windows verification at
385b028 is running in weighted run 49032211697 and queued in product run
49032212028. The prior product attempt at a15033b may still be active.

The independently reviewed glossary UTF-8 and file-read repair is on the
branch. Domain tests 37/37, clippy and the fresh original comparison gate
1228/1228 passed. The direct glossary experiment remains outside the app.
Its JSON diagnostic and generated binding message discrepancies remain open.

## 1d825bf checkpoint

The weighted Windows run at 385b028 got past LNK1104. MSVC could open the
relative import archive, then reported 24 LNK2019 unresolved references.
The actual pinned DLL exports the exact sampled names from the errors.
Two independent Linux-hosted Windows COFF cross-links verified that the
Rust toolchain's LLVM librarian makes a working import archive from the
pinned PE exports. Detailed annotations and probe evidence are in
`ct2-engine/tools/evidence/`.

At 1d825bf the builder uses that librarian only to create the import
archive. It checks all 13,916 exports against the archive index before
MSVC builds and links the /MD shim. Six release tests and clippy passed.
The branch was pushed and Windows weighted run 49033068780 and ZIP run
49033068710 now verify this revision. Linux weighted ASR passed on 385b028.

Glossary JSON research retained 131 unchanged original cases. 102 still
differ, including grammar diagnostics and accepted Python value boundaries.
A small prefix-only proposal is isolated and under review. No parser
equivalence or registry closure is claimed. See
`research/glossary-json-diagnostics.md`.

Local commit `ca83561` integrates the reviewed glossary JSON prefix rules.
The rebuilt production probe matched 6,824 out of 6,919 fresh pairs and
retained the 95 failures. Domain tests 38/38, clippy and the unchanged domain
bridge gate 1,228/1,228 pass. This local commit is held until the current
Windows run reports its result so the next push does not cancel that evidence.
The pending asset verification proposal still applies cleanly.

Latest checked state at 1d825bf. Linux weighted ASR and Linux core succeeded.
Windows core run 49033068751 failed the changed-asset rejection test again.
The identity correction itself passed its real Windows comparisons at c575926.
The Windows weighted job 150821569136 is still in its native build step and
the Windows ZIP run 49033068710 is active. The validated glossary prefix
commit remains local. PR21 is draft at 1d825bf and main is 80ede56. The
isolated fresh-verification patch still applies cleanly and awaits the user's
specific authorization. No registry decisions or lift have been made.

## Layered cutover

The user moved to separate PRs per layer, with ASR last. The integrated PR21 remains the reference experiment. PR22 (port/rust-domain-core, 31f12a9) adds only metrics/numerics and Python shadow tests. All 2,355 comparisons and seven Rust tests passed locally. Wait for green PR22 CI before merging its pinned head. Python remains the app entry point.

PR21 release ASR passed both authored suites at a1dd7f1. Its Windows ZIP run 49055545048 reached platform font comparisons and failed. ASR WER/CER/timing criteria and any external Python ASR worker remain design proposals. Reviewable roadmap in research/layered-migration.md. Do not confuse identity encoding with the changed-file upload safety test. The private verified snapshot alternative is being prototyped before the user decides whether to change upload behavior.
