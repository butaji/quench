// One step: one 32-bit store. Not vectorized.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
static _Alignas(64) uint8_t mem[131072];
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    for (uint32_t i = 0; i < n; i++) *(volatile uint32_t *)(mem + (i << 2 & 0xfffc)) = i;
    printf("%d\n", *(int *)(mem + 64));
}
