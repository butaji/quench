// The same, in place.
#include <stdio.h>
#include <stdlib.h>
static inline void swap(long *p, long *q) { long t = *p; *p = *q; *q = t; }
int main(int c, char **a) {
    static long v[9];
    for (int i = 1; i <= 8; i++) v[i] = i;
    long sum = 0;
    for (long r = atol(a[1]); r > 0; r--) {
        for (int i = 1; i <= 7; i++) { swap(v + 8, v + i); swap(v + i, v + 8); swap(v + i, v + i + 1); __asm__ volatile("" : : "r"(v) : "memory"); }
        sum += v[3];
    }
    printf("%ld\n", sum);
}
