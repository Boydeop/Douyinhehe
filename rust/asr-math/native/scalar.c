/* Platform libm fallback follows NumPy's npy_log10f/npy_hypotf calls. */
#include <math.h>
float douyin_scalar_log10(float x) { return log10f(x); }
float douyin_scalar_hypot(float x, float y) { return hypotf(x,y); }
