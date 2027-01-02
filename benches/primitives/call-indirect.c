// One step: a call through a table of four, whose contents the compiler does not know.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
__attribute__((noinline)) static uint32_t a(uint32_t x) { return x + 1; }
__attribute__((noinline)) static uint32_t b(uint32_t x) { return x ^ 5; }
__attribute__((noinline)) static uint32_t c(uint32_t x) { return x * 3; }
__attribute__((noinline)) static uint32_t d(uint32_t x) { return x - 7; }
static uint32_t (*table[4])(uint32_t) = {a, b, c, d};
int main(int argc, char **v) {
    (void)argc;
    uint32_t n = atol(v[1]);
    __asm__ volatile("" : : "r"(table) : "memory");
    uint32_t s = 0;
    for (uint32_t i = 0; i < n; i++) s = table[i * 7 & 3](s);
    printf("%d\n", (int)s);
}
