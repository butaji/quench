// One step: eight products of signed bytes, added in pairs into four running sums.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <immintrin.h>
static _Alignas(64) uint8_t mem[131072];
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    __asm__ volatile("" : : "r"(mem) : "memory");      // the contents are unknown from here
    __m128i sum = _mm_setzero_si128();
    for (uint32_t i = 0; i < n; i++) {
        __m128i a = _mm_cvtepi8_epi16(_mm_loadl_epi64((__m128i *)(mem + (i << 4 & 0x7ff0))));
        __m128i b = _mm_cvtepi8_epi16(_mm_loadl_epi64((__m128i *)(mem + 32768 + (i << 4 & 0x7ff0))));
        sum = _mm_add_epi32(sum, _mm_madd_epi16(a, b));
        __asm__("" : "+x"(sum));
    }
    printf("%d\n", _mm_cvtsi128_si32(sum));
}
