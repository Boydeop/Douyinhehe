# Independent scoped JSON prefix review

No production source, existing case, binding or verdict was edited. Reviewed frozen prefix source SHA256 `f5bf8ac45f69bad870446a5b20b525768df0cdc99a15d32d20b38ccbb4b11d50`.

207 targeted outcomes pass: 115 intercepted errors exactly match unchanged `json.loads` evaluated twice, while all 70 original-successful inputs delegate. The cases cover EOF, whitespace, BOM at entry/after whitespace, illegal first object-key characters, quote/empty-object boundaries, non-ASCII/control lookahead, and ordinary/nonfinite/surrogate-escape values that must not be intercepted. Inputs undergo the real text-file universal-newline step before the prefix call. This independently checks the candidate only; it does not claim serde's delegated results match Python.

The source proof is local to each rule. Python `json.loads` rejects a leading U+FEFF before decoding any value. Only the four JSON whitespace characters can precede an empty document's EOF error. Python JSONObject performs its quote/closing-brace first-key lookahead before scanning any key/value, so every other lookahead fails at that point regardless of suffix. Everything preceding the reported first-key position is ASCII whitespace or `{`; consequently the byte offset used there equals Python's code-point offset. Accepting the quote or `}` lookahead delegates all further grammar and values. Prefix rules do not consume constants or escaped strings, including lone surrogate escape spellings. There is no claim that these are the maximal set of possible safe prefix rules.

No remaining correctness finding in those three scoped rules. This is a worthwhile small fidelity repair for real empty/BOM/malformed-first-key glossary files, provided it runs after successful read/decode/newline normalization and before the existing JSON parser. It cannot pass or close the full glossary contract. The owner's 95 complete-corpus native mismatches remain open, including accepted-value differences.

Optional simplification before integration: scan leading ASCII JSON whitespace once; EOF then implements the all-whitespace rule, and the same offset starts first-object lookahead. This avoids separate `chars().all()`/`count()`/leading-byte scans. Keep any production error construction in the existing DomainError style instead of nesting the scratch display's `JSONDecodeError:` prefix. Neither observation is a defect in the frozen scratch-only proposal.

Reproduce using existing rustc, no Cargo target or dependencies:

```
RUSTUP_HOME=/workspace/scratch/rustup /workspace/scratch/cargo/bin/rustc --edition=2024 review-wrapper.rs -o /tmp/glossary-json-prefix
/workspace/Douyinhehe/.venv/bin/python review.py
```

The wrapper deliberately references the frozen scratch source path. `review.py` verifies it remains byte-identical to the retained proposal before running. `review.json` retains every original observation and candidate decision.
