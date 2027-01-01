// A byte each, eight marks a round.
#include <stdio.h>
#include <stdlib.h>
int main(int c, char **v) {
    static const int primes[] = {2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53, 59, 61, 67};
    static char flags[5600];
    for (int i = 1; i <= 5000; i++) flags[i] = 1;
    long n = 0;
    for (long r = 1, m = atol(v[1]); r <= m; r++) {
        for (int p = 0; p < 19; p++) {
            long s = primes[p];
            char *f = flags + 2 * s, *end = flags + 5000;
            for (; f + 7 * s <= end; f += 8 * s) {
                f[0] = 0; f[s] = 0; f[2 * s] = 0; f[3 * s] = 0;
                char *g = f + 4 * s;
                g[0] = 0; g[s] = 0; g[2 * s] = 0; g[3 * s] = 0;
            }
            for (; f <= end; f += s) *f = 0;
        }
        __asm__ volatile("" : : "r"(flags) : "memory");
        n += !flags[r % 5000 + 1];
    }
    printf("%ld\n", n);
}
