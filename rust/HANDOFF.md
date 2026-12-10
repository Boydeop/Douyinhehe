# Planning checkpoint

Load the user-invoked [Rust Anything whole-app skill](https://github.com/erkamyaman/rust-anything/blob/78f84efb25549b76869c363a20f0f7173f972236/skills/rust-anything/whole-app.md) and read [MAP.md](MAP.md), [DECISIONS.md](DECISIONS.md), [GLOSSARY.md](GLOSSARY.md) and the cited [research](research/) before continuing.

- Branch: `rewrite/rust-feature-parity`; reference/main `80ede5664f4b3b0d37368019853272dd572626df`.
- State: research and plan only, no Rust unit implementation, no application source edits, no front door or bridge, no app fallback rate measured, no gates passed.
- Original baseline rerun: 262 tests passed. This is original-code evidence only.
- Tool analysis incorrectly reduces the product to CLI; the desktop acceptance map corrects that limitation explicitly.
- Registry baseline: 916 uncovered + 6 unattested families = 922 blockers; zero waivers/attestations/bindings. Do not mark any closed without evidence or the required specific user decision.
- Next permitted action: obtain the user's decisions on the proposed plan, engine policy, UI choice and checkpoint policy. Read the actual reply; do not interpret elapsed time as approval.
- Proposed first implementation: claim `affiliate.py` in MAP, then bridge the source file with temporary scaffold bindings, record original behavior and tests, write Rust faithfully, diff/gate/benchmark and obtain a fresh review. It has not started.

Cloud-local tools (not portable project dependencies): `/workspace/scratch/cargo/bin`, `CARGO_HOME=/workspace/scratch/cargo`, `RUSTUP_HOME=/workspace/scratch/rustup`, `/workspace/scratch/rust-anything-tool/node_modules/.bin/rust-anything`. Include these bin directories on PATH when executing here. The active agent has read the skill manually; do not try to write protected global Codex settings merely because doctor reports MCP registration absent.
