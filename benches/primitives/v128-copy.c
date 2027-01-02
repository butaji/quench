// One step: 16 bytes moved by one vector load and store.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <immintrin.h>
static _Alignas(64) uint8_t mem[131072];
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    __asm__ volatile("" : : "r"(mem) : "memory");      // mem is used elsewhere, for all the compiler knows
    for (uint32_t i = 0; i < n; i++) {
        _mm_store_si128((__m128i *)(mem + 32768 + (i << 4 & 0x7ff0)), _mm_load_si128((__m128i *)(mem + (i << 4 & 0x7ff0))));
        __asm__ volatile("" : : : "memory");
    }
    printf("%d\n", *(int *)(mem + 40000));
}
