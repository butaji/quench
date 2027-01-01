// A byte each.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int main(int c, char **v) {
    static char flags[5001];
    long n = 0;
    for (long r = 1, m = atol(v[1]); r <= m; r++) {
        memset(flags + 1, 1, 5000);
        __asm__ volatile("" : : "r"(flags) : "memory");
        n += flags[r % 5000 + 1];
    }
    printf("%ld\n", n);
}
