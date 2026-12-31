// Storage: a tree of small lists, four children each, seven deep. One step: one list. C takes them from one block.
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
static char pool[1 << 20], *top;
static long cnt;

static void **bld(long d) {
    cnt++;
    void **a = (void **)top;
    if (d == 1) {
        top += 32;
        a[0] = (void *)3;
        a[1] = a[2] = a[3] = 0;
        return a;
    }
    top += 48;
    a[0] = (void *)4;
    for (int i = 1; i <= 4; i++) a[i] = bld(d - 1);
    return a;
}

double run(long n) {
    long s = 0;
    for (long i = 0; i < n; i++) {
        top = pool;
        cnt = 0;
        bld(7);
        s += cnt;
        __asm__ volatile("" ::"r"(pool) : "memory");
    }
    return s;
}

int main(int c, char **v) { printf("%.0f\n", floor(run(atol(v[1])))); }
