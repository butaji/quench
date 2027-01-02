// One step: one product of doubles added to a running sum.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
static _Alignas(64) uint8_t mem[131072];
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    __asm__ volatile("" : : "r"(mem) : "memory");      // the contents are unknown from here
    double f = 0;
    for (uint32_t i = 0; i < n; i++) {
        f += *(double *)(mem + (i << 3 & 0x7ff8)) * *(double *)(mem + 32768 + (i << 3 & 0x7ff8));
        __asm__("" : "+x"(f));
    }
    printf("%d\n", (int)f);
}
