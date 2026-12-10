# Rust migration plan: Douyinhehe (Python)

1 package, 57 source files (7683 lines), 28 test files, 0 UI files, grouped into 4 units.

| Ready | Caution | Blocked | Keep in source language |
| ---: | ---: | ---: | ---: |
| 1 | 3 | 0 | 0 |

## Start here

Best first ports: safe to port (readiness) and worth porting (loops and string work, tests, size).

| # | Unit | Lines | Priority | Readiness | Tests | Bridge | Main risks |
| ---: | --- | ---: | ---: | ---: | ---: | --- | --- |
| 1 | `src/douyinhehe/` | 6444 | 27 | 0 | 28 | PyO3 | String offsets and slicing (51); Hash iteration order (23); Regex features the `regex` crate lacks (22) |

### `src/douyinhehe/`

6444 lines in 43 files, wave 0, priority 27, readiness 0, bridge **PyO3**.

- 7 PyPI dependencies not in the crate table: check them by hand.
- Import cycle with src/douyinhehe/controllers/: port them together.
- Imports `src/douyinhehe/controllers/`: port it first, or port them together.
- 28 test files import it directly.
- Status caution: listed under start here only because fewer than three units are ready. Read its risks before you pick it.
- String offsets and slicing x51: `src/douyinhehe/app.py:382`, `src/douyinhehe/assets.py:57`, `src/douyinhehe/batch.py:289`
- Hash iteration order x23: `src/douyinhehe/affiliate_reports.py:34`, `src/douyinhehe/batch.py:32`, `src/douyinhehe/batch.py:162`
- Regex features the `regex` crate lacks x22: `src/douyinhehe/app.py:245`, `src/douyinhehe/batch.py:289`, `src/douyinhehe/cta_presets.py:29`
- Regexes built at runtime x1: `src/douyinhehe/app.py:263`
- Dynamic typing x139: `src/douyinhehe/app.py:66`, `src/douyinhehe/app.py:315`, `src/douyinhehe/app.py:381`
- Class inheritance x25: `src/douyinhehe/app.py:46`, `src/douyinhehe/app.py:72`, `src/douyinhehe/channel_settings.py:23`
- Division and modulo x25: `src/douyinhehe/batch.py:188`, `src/douyinhehe/editor_ops.py:141`, `src/douyinhehe/editor_ops.py:142`
- Generators x8: `src/douyinhehe/batch.py:246`, `src/douyinhehe/core.py:160`, `src/douyinhehe/submissions.py:72`
- State outside the arguments (globals, environment) x7: `src/douyinhehe/__main__.py:95`, `src/douyinhehe/core.py:28`, `src/douyinhehe/core.py:29`
- Concurrency x4: `src/douyinhehe/batch.py:243`, `src/douyinhehe/processes.py:26`, `src/douyinhehe/processes.py:128`
- Integer width and overflow x1: `src/douyinhehe/file_ops.py:88`
- Exceptions x322: `src/douyinhehe/__main__.py:18`, `src/douyinhehe/__main__.py:45`, `src/douyinhehe/__main__.py:58`
- Number semantics x82: `src/douyinhehe/app.py:80`, `src/douyinhehe/app.py:81`, `src/douyinhehe/app.py:351`
- Clock and random numbers x29: `src/douyinhehe/assets.py:57`, `src/douyinhehe/core.py:33`, `src/douyinhehe/core.py:61`

## Order by package

Packages come after the workspace packages they use. Inside a package, port by wave: a unit's imports are in earlier waves.

### 1. douyinhehe (`.`, portable, 28 test files)

| Wave | Unit | Status | Lines | Readiness | Bridge | Main risks |
| ---: | --- | --- | ---: | ---: | --- | --- |
| 0 | `src/douyinhehe/controllers/` | caution | 760 | 55 | PyO3 | String offsets and slicing (2); Hash iteration order (2) |
| 0 | `src/douyinhehe/` | caution | 6444 | 0 | PyO3 | String offsets and slicing (51); Hash iteration order (23) |
| 1 | `launcher.py` | ready | 4 | 100 | PyO3 | - |
| 1 | `scripts/` | caution | 475 | 59 | PyO3 | String offsets and slicing (5); State outside the arguments (globals, environment) (8) |

## PyPI dependencies

| Package | Units | Rust | Fit | Note |
| --- | ---: | --- | --- | --- |
| `pyside6` | 3 | ? | unknown |  |
| `f2` | 1 | ? | unknown |  |
| `faster-whisper` | 1 | ? | unknown |  |
| `google` | 1 | ? | unknown |  |
| `keyring` | 1 | ? | unknown |  |
| `pyttsx3` | 1 | ? | unknown |  |
| `rapidocr` | 1 | ? | unknown |  |
| `yt-dlp` | 1 | ? | unknown |  |
| `pil` | 1 | image | partial |  |
| `httpx` | 2 | reqwest | good |  |

## Risk guide

- **String offsets and slicing** (High): Rust slices strings at UTF-8 byte offsets that fall on character boundaries. Convert offsets from the source's indexing units as needed and test with non-ASCII text.
- **Regex features the `regex` crate lacks** (High): Lookaround, backreferences and the `y` flag are not in the `regex` crate. Use `fancy-regex` for those patterns, or rewrite them, and test them on non-ASCII text: `\w`, `\b` and case-insensitive matching differ between engines even where a pattern compiles. JS `/i` without `u` never matches a non-ASCII letter to an ASCII one, Rust `(?i)` does (`ſ` matches `s`, the Kelvin sign `K` matches `k`): write `(?i-u)` or compare with `eq_ignore_ascii_case`.
- **Regexes built at runtime** (High): Patterns come from data or config, in the original language's regex syntax. Rust regex syntax differs, so user-visible behavior can change. Pin it with tests on real patterns.
- **Dynamic typing** (Medium): Values whose shape is checked at runtime need an explicit Rust enum or `serde_json::Value`.
- **Exceptions** (Low): Represent source exceptions with `Result`. Preserve the original exception type and message when errors cross the bridge.
- **Generators** (Medium): Lazy generators become iterators, or return a collected Vec across the bridge.
- **Class inheritance** (Medium): Class hierarchies become traits plus composition; `instanceof` checks become enums.
- **Number semantics** (Low): Python ints have no width: `&`, `|`, `^` and `>>` work on any size and read a negative number as two's complement with endless sign bits (`(1 << 70) | 1` is exact). A Rust integer has a fixed width: pick `i64`, `i128` or a bignum crate deliberately, and test negative values and values past 64 bits.
- **Integer width and overflow** (Medium): Python ints never overflow; C, Go and Java ints wrap or are undefined on overflow. Pick i64, i128 or a bignum crate deliberately, and use wrapping_* where the source wraps.
- **Division and modulo** (Medium): Python integer `//` and `%` floor toward negative infinity and the remainder takes the sign of the divisor. Rust `/` and `%` truncate. `div_euclid` and `rem_euclid` equal the floor forms only for a positive divisor (`7.div_euclid(-2)` is -3, Python's `7 // -2` is -4): write `q = a / b; if a % b != 0 && (a < 0) != (b < 0) { q - 1 }` and `r = a % b; if r != 0 && (r < 0) != (b < 0) { r + b }`, and record negative divisors. Floats floor too, but the formulas are for ints: `1.0 // 0.1` is 9.0 where `(1.0 / 0.1).floor()` is 10. A zero divisor raises ZeroDivisionError for ints and floats, where Rust panics for ints and gives an infinity or NaN for floats. Ints never overflow in Python, but `i64::MIN / -1` and `i64::MIN % -1` panic in Rust: use `checked_div` for the first and `wrapping_rem` for the second, whose answer is 0.
- **Hash iteration order** (High): Set and map iteration order comes from the source language's hash function. A port cannot reproduce it: sort before output, or make the order part of the contract.
- **Concurrency** (Medium): Threads, goroutines and locks need a design in Rust (channels, Send/Sync), not a line-by-line translation; keep concurrency in the caller where possible.
- **Clock and random numbers** (Low): Results that depend on the time or on random numbers differ on every run, so a plain recording cannot pin them down. Record with `record --pin-clock` (TS/JS with the napi bridge, Python): `Date.now()`, `new Date()` and `Math.random` (`time.time`, `datetime.now` and `random`) then return fixed values during record, diff and gate, and the port reads the same ones from `src/port/pinned.rs` (`now_ms()`, `random()`, a documented mulberry32). Or pass the time and the seed in as parameters.
- **State outside the arguments (globals, environment)** (Medium): A function that reads or changes a module, package or global variable, or reads the environment, does not depend on its arguments alone: a port owns a second copy of the variable (other code of the source module no longer sees its changes) and a recording holds this machine's value. `bridge` keeps such an export in the source language; port it together with the state, or pass the state in as a parameter.

## Whole app

Shape: **cli**.

| Entry point | Kind | Found from |
| --- | --- | --- |
| douyinhehe: `douyinhehe.__main__:main` | cli | pyproject.toml scripts |
| `launcher.py` | cli | `if __name__ == "__main__"` at launcher.py:4 |
| `scripts/benchmark_history_discovery.py` | cli | `if __name__ == "__main__"` at scripts/benchmark_history_discovery.py:96 |
| `scripts/benchmark_overlay_queries.py` | cli | `if __name__ == "__main__"` at scripts/benchmark_overlay_queries.py:154 |
| `scripts/benchmark_task_resources.py` | cli | `if __name__ == "__main__"` at scripts/benchmark_task_resources.py:145 |
| `scripts/ci_check.py` | cli | `if __name__ == "__main__"` at scripts/ci_check.py:27 |
| `scripts/f2_worker.py` | cli | `if __name__ == "__main__"` at scripts/f2_worker.py:94 |
| `src/douyinhehe/__main__.py` | cli | `if __name__ == "__main__"` at src/douyinhehe/__main__.py:165 |

### Every dependency

| Dependency | Declared | Used by | Rust | Fit | Note |
| --- | --- | --- | --- | --- | --- |
| `pyside6` | no | 3 | ? | unknown |  |
| `f2` | no | 1 | ? | unknown |  |
| `faster-whisper` | no | 1 | ? | unknown |  |
| `google` | no | 1 | ? | unknown |  |
| `keyring` | yes | 1 | ? | unknown |  |
| `pyttsx3` | no | 1 | ? | unknown |  |
| `rapidocr` | no | 1 | ? | unknown |  |
| `yt-dlp` | no | 1 | ? | unknown |  |
| `pillow` (also `pil`) | yes | 1 | image | partial |  |
| `httpx` | yes | 2 | reqwest | good |  |

### Pieces, in port order

- wave 0: `src/douyinhehe/`, `src/douyinhehe/controllers/`, tangled: one piece (7204 lines)
- wave 1: `launcher.py` (4 lines)
- wave 1: `scripts/` (475 lines)

### Decisions for the user

**D1** (shape): The app is a cli, entered through douyinhehe (douyinhehe.__main__:main), launcher.py, scripts/benchmark_history_discovery.py, scripts/benchmark_overlay_queries.py, scripts/benchmark_task_resources.py, scripts/ci_check.py, scripts/f2_worker.py, src/douyinhehe/__main__.py. Port every entry point, in that shape?

> Yes: a clap front door (`app front-door`) takes every command over first

**D2** (dependency pyside6): Which crate replaces pyside6 (used by 3 units)?

> Research it against primary sources into rust/research/pyside6.md before porting what uses it

**D3** (dependency f2): Which crate replaces f2 (used by 1 unit)?

> Research it against primary sources into rust/research/f2.md before porting what uses it

**D4** (dependency faster-whisper): Which crate replaces faster-whisper (used by 1 unit)?

> Research it against primary sources into rust/research/faster-whisper.md before porting what uses it

**D5** (dependency google): Which crate replaces google (used by 1 unit)?

> Research it against primary sources into rust/research/google.md before porting what uses it

**D6** (dependency keyring): Which crate replaces keyring (used by 1 unit)?

> Research it against primary sources into rust/research/keyring.md before porting what uses it

**D7** (dependency pyttsx3): Which crate replaces pyttsx3 (used by 1 unit)?

> Research it against primary sources into rust/research/pyttsx3.md before porting what uses it

**D8** (dependency rapidocr): Which crate replaces rapidocr (used by 1 unit)?

> Research it against primary sources into rust/research/rapidocr.md before porting what uses it

**D9** (dependency yt-dlp): Which crate replaces yt-dlp (used by 1 unit)?

> Research it against primary sources into rust/research/yt-dlp.md before porting what uses it

**D10** (dependency pillow): pillow maps to image only in part (used by 1 unit). Use it?

> Use image, and record cases for the behavior it does not cover

**D11** (tangled units): src/douyinhehe/, src/douyinhehe/controllers/ import each other (7204 lines). Port them as one piece?

> Yes: one piece in wave 0, no glue between its parts

