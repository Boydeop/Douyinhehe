# Evidence snapshots

These reports are captured outputs, not test inputs or production data. They are
not a substitute for running the exact checks on the current source revision.

- `media-contract-gate-2026-12-11.json`: ordinary rust-anything gate, 261/261 exact,
  all checks passing; exact messages/key order, no tolerance/known/dropped cases.
- `ocr-linux-comparison.json`: read-only original pipeline twice versus immutable
  authored corpus and native OCR, 10/10 exact. Versions, commit, binary/runtime,
  model and corpus hashes are in the report. Its commit/hash is the actual capture
  snapshot and must not be rewritten to imply a later build was tested.
- `layout-linux-platform.json`: 144 fresh exact platform-font comparisons, each
  against two unchanged original calls, with Pillow/font/binary hashes. Windows
  must run this same helper for its own platform fonts.

Combined CPU native-ocr/native-asr/test-fixtures tests passed after these checks
(12 unit tests, downloader boundary, full ten-frame OCR acceptance, 244 historical
cases and four integration tests including real FFmpeg). ASR recognition/SRT
parity, Windows speech and Windows full-product runtime remain separate acceptance
items as documented in STATUS.md and ASR_STATUS.md.
