// One step: a call of env.f, which stays a call.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
__attribute__((noinline)) static uint32_t f(uint32_t x) {
    __asm__ volatile("");
    return x + 3;
}
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    uint32_t s = 0;
    for (uint32_t i = 0; i < n; i++) s = f(s);
    printf("%d\n", (int)s);
}
