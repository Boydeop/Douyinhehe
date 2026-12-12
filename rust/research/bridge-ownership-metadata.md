# Application-root bridge ownership correction — 2026-12-12

This change corrects four bridges' source ownership metadata. It is **not** a
waiver, manual case binding, original-export coverage expansion, original-app
fallback removal, or whole-application completion claim.

The tool includes a bridge in the application inventory only when its canonical
`Manifest.root` equals the application root (`sources.rs:307`). Four valid
recorded bridges instead used `rust/reference` as their root. The actual fourth
folder is `integrations-contract-rs`, not `integrations-rs`.

| Bridge | Old root | New root | Canonically unchanged original unit | Cases |
| --- | --- | --- | --- | ---: |
| `domain-rs` | `../reference` | `../..` | `/workspace/Douyinhehe/rust/reference/domain_oracle.py` | 1228 |
| `storage-identity-rs` | `/workspace/Douyinhehe/rust/reference` | `../..` | `/workspace/Douyinhehe/rust/reference/storage_identity_oracle.py` | 224 |
| `storage-project-rs` | `/workspace/Douyinhehe/rust/reference` | `../..` | `/workspace/Douyinhehe/rust/reference/storage_project_oracle.py` | 53 |
| `integrations-contract-rs` | `/workspace/Douyinhehe/rust/reference` | `../..` | `/workspace/Douyinhehe/rust/reference/integrations_oracle.py` | 63 |

`unit` and every `exports[].file` now have the `rust/reference/` prefix.
`classes` and `js_only` are empty in these four manifests. Every before/after
canonical source path and source SHA was checked; no original file was moved or
edited. Export names, signatures and all other comparison/end-state settings
remain unchanged.

## Backup and unchanged-recording proof

Before metadata or generated-file edits, complete copies of all four crates
(manifests, cases, pins, generated bindings, native modules and prior provenance)
were saved outside the repository:

`/workspace/scratch/bridge-ownership-backup-20261212T155815Z`

The backup contains 30/29/29/29 files respectively, no symlinks, plus copies and
SHA-256 identities of the original units. Its file hash manifest is retained as
`bridge-ownership-evidence/backup-manifest.json`; preparation verified every
saved file against that manifest.

The given input fixtures alone omit the earlier generated cases. Therefore an
input-only projection of **every old case**, in its original order and with all
duplicates, was saved outside the repository. It contains only `fn`, `args` and
optional `kwargs`, retaining raw reviewed-codec markers; no answers/post-state
were fed into the recorder. The reviewed tool's `--count 0` generates no base
cases, required-parameter traps or nested cases, so it adds no inputs here.

Each bridge was normally rerecorded **twice**, using that complete projection,
`--count 0 --messages`, without `--from-tests`. All eight resulting case files
are **byte-identical** to their pre-change backups. The comparison also used
the reviewed Python driver's decoder and checked ordered typed values,
float64 bits, input/result/error fields and recorded post-state. Decoder/
encoder ASTs match the reviewed pre-change drivers. No test/case/input was
dropped, deduplicated, reordered, accepted as different or given a tolerance.

| Bridge | Unchanged `cases.jsonl` SHA-256 |
| --- | --- |
| domain | `9e0d4f71c44c90d04253ba901dec0ef3e39dbe809cb0f072da80d86604c67d61` |
| identity | `d6c52a69381fa2ce5f33e795defbc9689d8819e1d2c8a5f6a052a4041c9053e3` |
| project | `c027098378e33835ad587437c1e927d9707dabee4e44ac5f5c7c3c660a5e8d33` |
| integrations | `394b6db18b85adb5024ddfa45b676832d61dbe8bd544f3ddb6267d36652f7d57` |

Normal `refresh` regenerated bindings with the already independently reviewed
codec-patched tool. Three older generated PyO3/facade codecs thereby gained the
reviewed literal-marker dictionary escaping; no generated file was hand-edited.
Every `src/port.rs` remains byte-identical. The `recorded-from.json` path-qualified
fingerprint and coverage file name changed through normal recording; case hashes
and adapter coverage scope did not change. This is not broader original-class
or application-source coverage.

The first integrations recording aborted at Qt initialization because the
headless environment variable was omitted. The tool retained the old recording;
no changed result/drop was accepted. With the documented
`QT_QPA_PLATFORM=offscreen`, both normal 63-case recordings were byte-identical.
That initial environment error is retained as evidence.

## Fresh normal build, benchmark and gate

Commands used the reviewed binary
`/workspace/scratch/rust-anything-codec-target/debug/rust-anything`, the actual
repository `.venv` on PATH, `QT_QPA_PLATFORM=offscreen` and the existing
`/workspace/scratch/rust-target`. No new model target was built.

For each bridge, sequentially:

```sh
rust-anything refresh rust/<bridge>
rust-anything record rust/<bridge> --count 0 --messages --inputs <full-ordered-input-projection>
# Verify against the immutable pre-change copy, then repeat record + verify.
rust-anything build rust/<bridge>
rust-anything bench rust/<bridge> --json
rust-anything gate rust/<bridge> --json
```

All normal gates pass: **1228/1228, 224/224, 53/53, 63/63**. Comparison flags are
exact messages and key order, no float tolerance, zero known differences,
dropped cases or unchecked messages. Domain additionally passed 44 fresh and
50 perturbed inputs; the other three held-out checks explicitly found nothing
new and checked their recordings only. No gate was weakened or forced.

Measured bridge-inclusive adapter benchmarks (not whole-application speed):

| Bridge | Original ns/call | Rust ns/call | Original/Rust |
| --- | ---: | ---: | ---: |
| domain | 215672.68 | 32260.67 | 6.69× |
| identity | 3488.78 | 3426.26 | 1.02× |
| project | 2991.56 | 8122.67 | 0.37× |
| integrations | 257108.56 | 22041.78 | 11.66× |

The project adapter remains slower across the temporary bridge. These are
measured mixed adapter workloads, not a claim that metadata changes improve
performance or that the full application has these ratios.

## Inventory and scope

All seven canonical roots now equal the application root; all original absolute
units and case counts remain unchanged:

`affiliate-metrics-rs` 331; `domain-rs` 1228; `storage-identity-rs` 224;
`storage-project-rs` 53; `media-contract-rs` 261;
`integrations-contract-rs` 63; `runtime-redact-rs` 239.

This fixes inventory visibility only. It does not automatically close the 604
original exports, change the ledger, or establish additional original behavior.
No decisions, bindings, waivers, known-diffs, original source, business logic or
application entry were edited. Cases and port sources were checked again after
all gates and still match the backup byte-for-byte.

Full per-bridge gates/benchmarks, both recording comparisons, input/path proof,
verification method and before/after inventories are retained under
`bridge-ownership-evidence/`. Cloud-local captures also live under
`/workspace/scratch/native-final-gates/app-root-ownership/`; previous gate
captures were not overwritten. Fresh independent peer review passed: the
reviewer verified every backup hash, the exact allowed manifest transformation,
all canonical original paths, answer-free ordered input projections, byte
identity through both recordings/current gates, unchanged ports and the normal
reviewed-codec generated changes. The separate review is retained at
`unit-execution-reach/ownership-peer-review.json`. Coordinator acceptance and
the distinct full-application obligations remain separate.
