// One step: four products added into a running vector. Relaxed, so unfused is allowed, and its chain is the shorter one.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <immintrin.h>
static _Alignas(64) uint8_t mem[131072];
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    __asm__ volatile("" : : "r"(mem) : "memory");      // the contents are unknown from here
    __m128 sum = _mm_setzero_ps();
    for (uint32_t i = 0; i < n; i++) {
        __m128 a = _mm_load_ps((float *)(mem + (i << 4 & 0x7ff0)));
        __m128 b = _mm_load_ps((float *)(mem + 32768 + (i << 4 & 0x7ff0)));
        sum = _mm_add_ps(sum, _mm_mul_ps(a, b));
        __asm__("" : "+x"(sum));
    }
    printf("%d\n", _mm_cvtsi128_si32(_mm_castps_si128(sum)));
}
