/* Exact NumPy v2.5.5 SIMD log10 loop: nonoverlapping output, arbitrary stride,
   default-one padding of the final partial vector. BSD SVML source is separate. */
#include <immintrin.h>
#include <stddef.h>
extern __m512 __svml_log10f16(__m512);
void douyin_svml_log10(const float *input, ptrdiff_t stride, float *output, size_t count) {
    while (count) {
        size_t size = count < 16 ? count : 16;
        float lane[16], result[16];
        for (size_t i=0;i<16;i++) lane[i]=i<size?input[(ptrdiff_t)i*stride]:1.f;
        _mm512_storeu_ps(result,__svml_log10f16(_mm512_loadu_ps(lane)));
        for (size_t i=0;i<size;i++) output[i]=result[i];
        count-=size;
        if (count) { input+=(ptrdiff_t)size*stride; output+=size; }
    }
}
