# Migration decisions

Only decisions explicitly made by the user are accepted. Technical recommendations below remain proposed; they do not grant waivers or relax recorded behavior.

## ADR-001: Preserve every existing feature

Status: accepted from the user's migration request.

Context: the user asks to rewrite the whole repository in Rust while keeping its existing features.

Decision: retain all nine desktop pages, optional processing engines, existing data and wire formats, project/edit state, reliability fixes, build/self-test affordances and developer utilities. Implement application logic in Rust; keep the original as the reference during migration.

Consequences: no placeholder GUI, omitted player/audio, removed OCR/ASR/TTS/download provider, weakened tests or premature cutover. A Rust wrapper around the original application is not completion.

## ADR-002: External download engines

Status: accepted by user through the architecture decision cards.

Context: the existing F2 worker is a Python application packaged by PyInstaller. Official `yt-dlp.exe` embeds Python too. FFmpeg/FFprobe, ONNX Runtime and CTranslate2 are native non-Python libraries/tools. Merely renaming F2/yt-dlp binaries or spawning them from Rust cannot support a claim that the complete shipped runtime contains no Python.

Decision: all application-owned code and UI become Rust; retain separately packaged third-party F2/yt-dlp engines where needed for existing downloader behavior, explicitly documented as Python-containing dependencies. Port the application's worker protocol/control/validation in Rust. No original application-module fallback is permitted at final cutover.

Alternative: forbid every Python runtime including third-party engines. This requires a separate faithful implementation of extraction, profile pagination, request signing, provider-specific error/fallback behavior and compatible updates, with live permitted-source acceptance before cutover. No equivalent ready replacement has been established. Do not silently remove providers or pretend that direct MP4 downloads cover those features.

Consequences: this decision changes architecture and the meaning of “all Rust”; neither choice is inferred without the user's answer.

## ADR-003: Native Rust desktop UI

Status: accepted by user through the architecture decision cards.

Decision: `eframe/egui`, with all application UI code in Rust and preserved workflow/content rather than pixel-identical Qt widgets. Validate real embedded video/audio/playback/seek/cancellation on Windows in an early spike; failure blocks the choice.

Alternatives: CXX-Qt plus QML (closer Qt multimedia stack, but non-Rust declarative views and C++ bridge artifacts); Slint (declarative views and separately engineered media integration). See [desktop research](research/desktop.md).

Consequences: Qt widget tests need behavior-equivalent Rust/UI tests. Native dialogs, fonts, keyboard input, DPI, player timing and accessibility require validation; image textures alone do not provide playback.

## ADR-004: First port and final end state

Status: accepted by user through the complete-plan approval card.

Decision: begin with `src/douyinhehe/affiliate.py` (`Metrics.as_dict`) as an independent source-file unit; use `--end-state scaffold` for temporary comparison bindings. The final application calls Rust directly and original Python stays reference until full cutover.

Consequences: no bridge or implementation has been generated before plan approval. Every unit must pass comparison/gate and fresh review. Exact errors, integer/float distinctions and Python rounding require real cases; there is no blanket tolerance or waiver.

## ADR-005: Execution checkpoints

Status: accepted by user through the architecture decision cards.

Decision: after approving the plan and architecture, authorize autonomous work through all waves, with progress at each wave and questions only for unresolved blockers or behavior differences. Keep changes on `rewrite/rust-feature-parity`; allow safe integration only after the complete parity, native-build and cutover gates.

Consequences: the skill's default pause after each unit is replaced only if the user approves this checkpoint policy. Approval does not authorize weakening any comparison, deleting reference behavior or making real external posts.
