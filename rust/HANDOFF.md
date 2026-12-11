# Active migration checkpoint

Load the user-invoked [Rust Anything whole-app skill](https://github.com/erkamyaman/rust-anything/blob/78f84efb25549b76869c363a20f0f7173f972236/skills/rust-anything/whole-app.md) and read [MAP.md](MAP.md), [DECISIONS.md](DECISIONS.md), [GLOSSARY.md](GLOSSARY.md) and the cited [research](research/) before continuing.

- Branch: `rewrite/rust-feature-parity`; reference/main `80ede5664f4b3b0d37368019853272dd572626df`.
- State: user approved complete plan, egui UI, external F2/yt-dlp engines and autonomous execution. Native domain/storage/runtime/media/integration/desktop/batch implementations exist. No existing Python application code has been replaced; the rewrite remains incomplete and must not be merged yet.
- Original baseline rerun: 262 tests passed. This is original-code evidence only.
- Tool analysis incorrectly reduces the product to CLI; the desktop acceptance map corrects that limitation explicitly.
- Registry baseline: 916 uncovered + 6 unattested families = 922 blockers; zero waivers/attestations/bindings. Do not mark any closed without evidence or the required specific user decision.
- Next action: continue approved implementation and acceptance work, without asking for approval of already approved architecture/waves. Only actual unresolved behavior differences/registry decisions may require user input.
- Metrics dataclass bridge was unsupported; a transparent oracle calls the unchanged original. Native Metrics and shared domain code exist, with fresh independent review. Marker-dictionary transport defect exposed a tool bug; separately patched upstream tool was independently reviewed and root reran 25 targeted tests. Use it only with documented limits; no verdict relaxation was approved.

Cloud-local tools (not portable project dependencies): `/workspace/scratch/cargo/bin`, `CARGO_HOME=/workspace/scratch/cargo`, `RUSTUP_HOME=/workspace/scratch/rustup`, `/workspace/scratch/rust-anything-tool/node_modules/.bin/rust-anything`. Include these bin directories on PATH when executing here. The active agent has read the skill manually; do not try to write protected global Codex settings merely because doctor reports MCP registration absent.

Current evidence (not whole-app parity): original262tests; domain922freshdifferentialcases and1136recordedinitialexact; storage224serializerrecordedcases+13nativetests; integrations51recordedexactgate+13nativetests; media244deterministiccases; nativeplayerLinuxmovingframes/PCM+6tests (null audio explicit). FullGUIcheckcompilesbutacceptanceongoing. Runtimefreshreviewfixesinprogress. CLIfrontdoor4/4replay,100%originalfallbackstill, notshippedascompleted. OCRneedsconfidence/kernelparity; ASRneedsactualmodel+SRTcorpus; Windowsbuildandrealvoicedeviceacceptancepending. Registrybaseline922blockersstillnotwaived; rerunactualstandingateachmilestone.
