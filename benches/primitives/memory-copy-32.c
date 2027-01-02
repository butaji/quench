// One step: 32 bytes copied by one vector load and store.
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
        _mm256_storeu_si256((__m256i *)(mem + 32768 + (i << 4 & 0x7ff0)), _mm256_loadu_si256((__m256i *)(mem + (i << 4 & 0x7ff0))));
        __asm__ volatile("" : : : "memory");
    }
    printf("%d\n", *(int *)(mem + 40000));
}
