// One step: a load whose address the previous one gave.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static _Alignas(64) uint8_t mem[131072];
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    memcpy(mem, (const uint8_t[]){4, 0, 0, 0, 8}, 5);
    __asm__ volatile("" : : "r"(mem) : "memory");      // the contents are unknown from here
    uint32_t s = 0;
    for (uint32_t i = 0; i < n; i++) s = *(uint32_t *)(mem + ((s + i) & 0xfffc));
    printf("%d\n", (int)s);
}
