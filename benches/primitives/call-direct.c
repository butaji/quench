// fib(10) by calls, each a real one: none is inlined, made a loop or computed once for all rounds.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
__attribute__((noinline)) static int fib(int n) {
    __asm__ volatile("");
    if (n < 2) return 1;
    int a = fib(n - 1);
    __asm__("" : "+r"(a));
    int b = fib(n - 2);
    __asm__("" : "+r"(b));
    return a + b;
}
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    uint32_t s = 0;
    for (uint32_t i = 0; i < n; i++) s += fib(10);
    printf("%d\n", (int)s);
}
