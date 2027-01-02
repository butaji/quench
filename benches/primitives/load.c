// One step: one 32-bit load added to the sum. Not vectorized.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
static _Alignas(64) uint8_t mem[131072];
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    __asm__ volatile("" : : "r"(mem) : "memory");      // the contents are unknown from here
    uint32_t s = 0;
    for (uint32_t i = 0; i < n; i++) {
        s += *(uint32_t *)(mem + (i << 2 & 0xfffc));
        __asm__("" : "+r"(s));
    }
    printf("%d\n", (int)s);
}
