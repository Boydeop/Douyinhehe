#include <immintrin.h>
#include <stddef.h>
extern __m512 __svml_log10f16(__m512);
void native_log10f16(const float *input, float *output, size_t count) {
  while (count >= 16) {
    _mm512_storeu_ps(output,__svml_log10f16(_mm512_loadu_ps(input)));
    input+=16; output+=16; count-=16;
  }
  if (count) {
    float tail[16], result[16];
    for (size_t i=0;i<16;i++) tail[i]=i<count?input[i]:1.f;
    _mm512_storeu_ps(result,__svml_log10f16(_mm512_loadu_ps(tail)));
    for(size_t i=0;i<count;i++) output[i]=result[i];
  }
}
