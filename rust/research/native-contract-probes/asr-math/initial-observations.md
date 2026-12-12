# Initial independent observations

The review tool transcript recorded these results before the math owner rebuilt the candidate. No pre-fix binary is retained by the reviewer, and after-fix output is not labeled as a before recording.

- `feature_size=1152921504606846976, n_fft=1`, filter mode: native exit 101, `capacity overflow` in RawVec. The same configuration with one f32 audio sample in extraction mode also exited 101. Actual original `FeatureExtractor` safely raised ValueError: `array is too big; `arr.size * arr.dtype.itemsize` is larger than the maximum possible size.`
- `feature_size=0, n_fft=18446744073709551615`, Hann mode: native exit 101, `capacity overflow`.
- One f32 input, logarithm offset 0/stride 0/count 18446744073709551615: native exit 101, `capacity overflow`.
- One float32 NaN or either infinity in extraction: original returned 80 NaNs; native returned 80 finite values `-1.5000002`.

The retained scripts reproduce the inputs unchanged. `boundaries.after.json` and `nonfinite.after.json` are independent final reruns after the owner repairs; the latter compares every f32 uint32 representation against the freshly recomputed original.
