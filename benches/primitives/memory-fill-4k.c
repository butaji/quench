// One step: 4096 bytes filled, by the C library's memset.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static _Alignas(64) uint8_t mem[131072];
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    __asm__ volatile("" : : "r"(mem) : "memory");      // mem is used elsewhere, for all the compiler knows
    for (uint32_t i = 0; i < n; i++) {
        memset(mem + 32768, i, 4096);
        __asm__ volatile("" : : : "memory");
    }
    printf("%d\n", *(int *)(mem + 40000));
}
