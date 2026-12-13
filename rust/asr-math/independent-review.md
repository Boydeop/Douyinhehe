# Independent ASR math review — 2026-12-12

Reviewed independently by `/root/port_domain`, with library repairs made by the
media owner. No production-media integration or original Python source was
changed by this reviewer. Final reviewed library source:
`f3004c915a3cf5b43ca714ad5d483e7006d7b88355e71093f80df4e09d519512`.
The independently authored migration-only driver is
`ci/independent_cases.py`, SHA
`fa5e190a5cfdf6982c4437fe4a4911a351cb967c76a9cbb8de4180f9867dc2b4`.

## Findings and verification

1. **Singleton matrix dispatch changed final tensor bits.** Default normalized
   S16 inputs of 5/40/80/159 samples, singleton mel rows and odd-FFT short inputs
   exposed 12 differing tensors in the original 55-case review corpus. A saved
   five-sample fixture proved the matrix-stage cause: NumPy's 80×1 mel product
   differed from direct SGEMM in 11 cells, matched direct SGEMV in every cell,
   and propagated to two final tensor differences. The repaired library uses
   the original GEMV/DOT/scalar dispatch before its normal SGEMM path. Every
   original failing input now matches.
2. **Configuration values/errors were over-restricted.** The unchanged original
   accepts `chunk_length=0`. Zero feature size yields its exact zero-reduction
   `ValueError`; zero sample rate, hop and FFT yield distinct `ZeroDivisionError`
   messages. Native formerly replaced these with one generic RuntimeError.
   The unchanged 12-case config corpus now matches tensor/stage bits and errors.
3. **Kernel verifier could accept stale passing reports.** With genuine old
   group reports present and a nonexistent native binary, all five child groups
   failed yet the original verifier returned exit 0 by reading old reports.
   The repaired verifier deletes outputs and rejects nonzero child status.
   Missing native targets, malformed success/error status, stale native data
   and wrong pinned-library hashes also fail closed. Before/after diagnostic
   logs and intentionally failing negative reports remain in evidence; they
   are negative-test results, not waived functional failures.

The initial scratch 55-case driver compared 53 successful tensors and recorded
two original zero-frame errors without a native pair. The tracked driver closes
that coverage gap explicitly. It keeps all 55 inputs and all 12 config inputs,
then appends `[NaN]`, `[+Inf]` and `[-Inf]` public-PCM cases requested by the
coordinator/reviewer. No existing input or comparison was loosened.

## Final bounded result

The tracked script passes **70/70 paired cases: 64 tensor cases and 6 exact error
cases**, with two stable original runs per case. Wherever the original
constructor succeeds, raw filter and Hann arrays also match exact bits. A
post-run comparison verifies all previous 67 input hashes and finite results
are unchanged. Each nonfinite case has 80 exactly matching uint32 cells; both
original and native contain `0x7fc00000`, with zero payload-bit differences.
NaNs are never normalized or compared using `isnan`/tolerance.

Fresh negative invocations return exit 1 for a failing child, a missing binary
and a wrong trusted BLAS hash. A pre-existing correct native tensor was removed
before the failing child; old passing master reports were replaced by explicit
failed reports. An additional protocol probe rejects exit 0 with error JSON.
Annotations are limited to eight case failures, 3,000 escaped characters each.

The ILP64 signatures, row/Fortran layout, retained library lifetime, reflected
framing, CPUID/OS dispatch guards, strided-view bounds, scalar/SVML paths and
asset provenance were inspected. Actual native OpenBLAS and SVML source hashes
match the recorded pins. The unchanged FeatureExtractor source is pinned at
`e403966dbc592a53695eea2aea24fa60bab50ef6755e0076b311f907be7a397c`.
Allocation-boundary unit checks and full WAV/codec/kernel reruns are separately
owned/reviewed; no physically huge allocation was attempted by this driver.

No additional ordinary correctness finding remains open from this review's
finite cases. Acceptance here is Linux x86_64 with the pinned native asset,
NumPy 2.5.5 and FasterWhisper 1.2.1. Windows/backend/original-input tensor CI,
complete ASR/SRT inference and whole-application lift remain separate gates.

## Reproduce

`--output` is a **directory**, containing `report.json` and per-case raw inputs
and outputs. Original tensors are saved only after the native child finishes;
the native program receives only PCM/configuration and a pinned BLAS component.

```sh
python rust/asr-math/ci/independent_cases.py \
  --binary /path/to/math_oracle \
  --blas /path/to/pinned/native/openblas \
  --output /scratch/math-evidence
```

The default hash comes from `ASSETS.json`'s Linux profile. Windows CI must pass
`--blas-sha <explicitly verified Windows native SHA256>`; the script never turns
an arbitrary library's observed hash into its own trust policy. Missing or
mismatching pins fail before native execution. The reference package versions
and original FeatureExtractor source hash are checked before comparisons.

Final Linux report and condensed raw-bit/negative summary:
`evidence/independent-review-70.json` and
`evidence/independent-review-summary.json`. The tested release oracle SHA is
`70b4dc8320718b47c3c4b178b989da536a3f5c93c6b4509eb4a81a75edfc14b0`.
