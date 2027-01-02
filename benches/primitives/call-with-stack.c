// One step: a call that takes 32 bytes of a stack in memory, writes its argument there and reads it back.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
static _Alignas(64) uint8_t mem[131072];
static uint32_t sp = 65536;
__attribute__((noinline)) static uint32_t f(uint32_t a) {
    uint32_t p = sp - 32;
    sp = p;
    *(uint32_t *)(mem + p) = a;
    __asm__ volatile("" : : : "memory");
    if (a & 1) f(2);
    sp = p + 32;
    return *(uint32_t *)(mem + p) + 1;
}
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    __asm__ volatile("" : : "r"(mem) : "memory");      // mem is used elsewhere, for all the compiler knows
    uint32_t s = 0;
    for (uint32_t i = 0; i < n; i++) s += f(i << 1);
    printf("%d\n", (int)s);
}
