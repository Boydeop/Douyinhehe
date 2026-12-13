# Native engine notice inventory

The runtime is extracted from the SHA-pinned official CTranslate24.9.1 wheel.
Component/source hashes and artifact origins are retained in the accompanying
provenance files and `ct2-runtime.json`. The builder copies this directory unchanged
and adds the exact CTranslate2 MIT and public half-header notices.

- CTranslate24.9.1: MIT, SYSTRAN/OpenNMT; native engine and pinned public headers.
- half2.2.0: MIT, Christian Rau; notice copied from the exact public header.
- nlohmann JSON3.11.2: MIT, Niels Lohmann; exact upstream license retained.
- oneDNN3.1.1: Apache2.0 and its third-party-program notices, matching upstream
  CTranslate2 wheel build recipe.
- MKL2025.3.0: Intel Simplified Software License, retained from the SHA-verified
  official Intel runtime wheel; the official CT2 recipe selects MKL2025.3.
- Windows Intel OpenMP2025.3.0: Intel developer-tools license and third-party
  notices. Its official wheel's libiomp5md.dll is bit-identical to the CT2 wheel's
  pinned dispatcher dependency.
- Linux GNU OpenMP: GPLv3 with GCC Runtime Library Exception3.1. The generic
  license texts are preserved from GCC's tagged source; this does not assert that
  the binary's compiler build version was inferred from its SONAME.
- Windows cuDNN9.10.2.21 dispatcher: NVIDIA license from its exact official runtime
  package. A bounded ZIP read verifies that package's dispatcher bytes match the
  CT2-bundled cudnn64_9.dll SHA; provenance distinguishes license-only ranged reads
  from complete wheel hashing. This bundle preserves only the upstream dispatcher,
  not the full external CUDA/cuDNN computational runtime or GPU drivers.

These are native dependencies, not a Python application/runtime distribution.
Hardware/model acceptance and final distribution inventory are separate checks;
no CUDA correctness or full third-party audit is inferred from a license copy.
