# Original CTA memoization preserved

The original `overlay_layout.layout_cta` has `@lru_cache(maxsize=256)`, and
`font_path` has `maxsize=1`. The first native implementation retained loaded
FreeType faces but omitted layout-result memoization. That made repeated calls
much slower even though cold layout calls were slightly faster.

The native implementation now has a thread-safe, bounded 256-entry LRU with all
layout parameters and selected font path in the key. It stores successful
results only, returns owned clones, and memoizes the default font path while
checking explicit environment overrides separately. No font measurement or fitting algorithm changed. A separately reproduced
whitespace regression now uses the existing domain Python whitespace rule for
U+001C–U+001F, preserving the original blank/word-separator behavior. No recorded
case changed.

Ordinary `rust-anything bench` on the same machine and 261 recorded cases:

| Capture | Original mean | Rust mean | Original / Rust |
|---|---:|---:|---:|
| Before cache | 26.28 µs | 5257.56 µs | 0.0050x |
| First cache capture | 26.63 µs | 22.00 µs | 1.21x |
| Cache capture before independent review | 26.61 µs | 18.99 µs | 1.40x |
| Reviewed final capture | 27.56 µs | 19.66 µs | 1.40x |

The Rust warm-workload cost fell about 239–277 times across these captures. These are bridge-inclusive
microbenchmarks on this machine, not a universal rendering or model-inference
speed claim. The exact 261-case gate also passed; no tolerated/known/dropped
cases or relaxed error comparison was used. The new unit regression checks
256-entry capacity, promotion on a cache hit, oldest-entry eviction and caller
mutation isolation.

Independent review also reproduced a corrupt first font candidate: the original
tries loading each candidate and skips failures, while native previously chose
the first existing file. Native now tries FreeType load + 18px sizing before
memoizing a successful default candidate. A real invalid-font/valid-font
regression protects the fallback; explicit configured font errors remain strict.

Validation after the final source change: 8 unit tests, 244 unchanged golden
cases, 4 integration tests (including real FFmpeg) and 144/144 fresh platform-font
comparisons passed. Combined native OCR/ASR all-target clippy passed with warnings
denied using the existing native build cache; no full model rebuild was needed.

Independent public probes additionally checked 96 exact original separator/canvas
cases, true LRU eviction/promotion, detached results, uncached errors, blank CTA
without a font, corrupt default-font fallback and 3200 concurrent calls across
eight threads. The reviewer reported no remaining scoped finding.
