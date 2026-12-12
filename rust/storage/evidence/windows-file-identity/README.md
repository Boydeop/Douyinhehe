# Windows FileIdentity fidelity

Actual Windows check [150810463791](https://github.com/Boydeop/Douyinhehe/actions/runs/49029689771/job/150810463791), source `d909934`, compared the same unchanged file using Python 3.12.10 `os.stat` and native `FileIdentity`. The retained annotation reports:

- Volume serial: original 333453060169384722; native 2695480082, its low 32 bits.
- Inode 2251799814365900 and size 7 already matched.
- Both native timestamps exceeded the original by 11644473600000000000ns: the Windows 1601→Unix 1970 epoch offset.

The correction uses the handle metadata strategy in CPython 3.12.10 [`_Py_attribute_data_to_stat`](https://github.com/python/cpython/blob/v3.12.10/Python/fileutils.c#L1108) and the [`win32_xstat` birth-time compatibility](https://github.com/python/cpython/blob/v3.12.10/Modules/posixmodule.c):

- A metadata-access handle with `FILE_FLAG_BACKUP_SEMANTICS` supports regular files and directories and follows links.
- `FILE_BASIC_INFO` supplies signed 100ns last-write and creation times; subtracting the epoch offset preserves pre-1970 values. `changed_ns` remains creation/birth time, matching Python 3.12's deprecated `st_ctime`, rather than `ChangeTime`.
- Optional `FILE_ID_INFO` supplies the full 64-bit volume serial and 128-bit file ID. If unavailable, the legacy volume/index are retained. An all-zero extended ID falls back to the legacy index while retaining the extended volume, as CPython does.
- `inode` is widened to `u128`; its JSON representation remains an integer. Tests cover the maximum 128-bit integer through string and `Value` JSON boundaries.

This supports ordinary Windows filesystem objects exposing `FILE_BASIC_INFO`, with the documented legacy-ID fallback when `FileIdInfo` is unavailable. The code uses CPython's handle conversion route; it does not reproduce every special-device or permission-error branch of the complete `os.stat` implementation.

Local Linux validation passes 19 storage tests and 17 integration tests, all-target storage clippy and formatting. A verbatim extraction of the production identity struct/function/helpers type-checks for `x86_64-pc-windows-msvc`; this checks Windows Rust/API types, not runtime behavior. The same-file probe now asserts all five fields against actual `os.stat` for a regular file, a negative/pre-1970 mtime and a directory. All three comparisons pass on Linux; post-fix Windows execution is pending CI.

The active cache/streaming/atomic-write function bodies remain byte-identical to their prior versions. This fidelity correction does not activate the separately reviewed fresh-verification proposal or claim to fix the observed metadata collision.
