// Havlak, DeltaBlue, CD: a list grows by one until it has 1,000, then its sum. One step: one element.
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

#ifndef VECTOR_APPEND_ASM
double run(long n) {
    long s = 0;
    for (long r = 0; r < n; r++) {
        long cap = 0, c = 0, *t = 0;
        for (long i = 1; i <= 1000; i++) {
            if (c == cap) {
                cap = cap ? cap * 2 : 4;
                t = realloc(t, cap * 8);
            }
            t[c++] = i;
        }
        for (long i = 0; i < c; i++) s += t[i];
        __asm__ volatile("" ::"r"(t) : "memory");
        free(t);
    }
    return s;
}
#else
double run(long n);
#endif

int main(int c, char **v) { printf("%.0f\n", floor(run(atol(v[1])))); }
