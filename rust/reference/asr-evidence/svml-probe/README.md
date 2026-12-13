# Native frontend feasibility probe

Diagnostic evidence only. No product code uses this directory. The original
NumPy 2.5.5 source pins SVML at the commit in `provenance.json`; its source and
BSD license are preserved here. The C wrapper calls the native vector function
without any Python API. It requires Linux x86_64 with AVX512 support; this ELF
assembly proves nothing about Windows COFF, macOS ABI or NumPy dispatch there.

Reproduce locally (choose a scratch output path):

```sh
cc -shared -fPIC -mavx512f probe.c svml_z0_log10_s_la.s -lm -o /tmp/asr-svml-probe.so
python verify.py --library /tmp/asr-svml-probe.so --output result.json
```

Optional `--openblas PATH` compares a direct ILP64 native SGEMM entry point from
the reference NumPy wheel's OpenBLAS library to NumPy matrix multiplication. That
library is not copied into this evidence folder or selected as a product engine.
Both comparisons inspect exact float32 bits and derive their expected answers
at runtime. A passing math probe does not waive a differing SRT or prove complete
frontend, native inference or platform parity.
