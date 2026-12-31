// DeltaBlue, Richards: a method of 64 objects of four classes. One step: one call.
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct S {
    long (*go)(struct S *, long);
    long a;
} S;

static long g0(S *s, long x) { return x + s->a; }

static long g1(S *s, long x) { return x - s->a; }

static long g2(S *s, long x) {
    long r = x * 3 % 1021;
    return r < 0 ? r + 1021 : r;
}

static long g3(S *s, long x) {
    long r = x % 7;
    s->a = r < 0 ? r + 7 : r;
    return x;
}

double run(long n) {
    long (*g[4])(S *, long) = {g0, g1, g2, g3};
    S *t[65];
    for (long i = 1; i <= 64; i++) {
        t[i] = malloc(sizeof(S));
        t[i]->go = g[(i * 7 + i / 5) % 4];
        t[i]->a = i;
    }
    long x = 1;
    for (long r = 0; r < n; r++)
        for (int i = 1; i <= 64; i++) x = t[i]->go(t[i], x);
    return x;
}

int main(int c, char **v) { printf("%.0f\n", floor(run(atol(v[1])))); }
