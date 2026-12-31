// Permute: every order of six numbers by swapping, calling itself. One step: one call of perm with its share of swaps.
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
static long v[7], cnt;

static __attribute__((noinline)) void perm(long n) {
    cnt++;
    if (n) {
        long m = n - 1;
        perm(m);
        for (long i = m; i >= 0; i--) {
            long t = v[n];
            v[n] = v[i + 1];
            v[i + 1] = t;
            perm(m);
            t = v[n];
            v[n] = v[i + 1];
            v[i + 1] = t;
        }
    }
}

double run(long n) {
    long s = 0;
    for (long r = 0; r < n; r++) {
        cnt = 0;
        perm(6);
        s += cnt;
    }
    return s;
}

int main(int c, char **v) { printf("%.0f\n", floor(run(atol(v[1])))); }
