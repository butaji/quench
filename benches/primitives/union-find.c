// Havlak: sets joined and found, with paths made shorter. One step: one of 1,000 nodes.
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct N {
    long id;
    struct N *up;
} N;

static N *find(N *x) {
    N *r = x;
    while (r->up != r) r = r->up;
    while (x != r) {
        N *u = x->up;
        x->up = r;
        x = u;
    }
    return r;
}

double run(long n) {
    N *t[1001];
    for (int i = 1; i <= 1000; i++) {
        t[i] = malloc(16);
        t[i]->id = i;
    }
    long s = 0;
    for (long r = 0; r < n; r++) {
        for (int i = 1; i <= 1000; i++) t[i]->up = t[i];
        for (int i = 2; i <= 1000; i++) find(t[i])->up = find(t[i / 2]);
        for (int i = 1; i <= 1000; i++) s += find(t[i])->id;
    }
    return s;
}

int main(int c, char **v) { printf("%.0f\n", floor(run(atol(v[1])))); }
