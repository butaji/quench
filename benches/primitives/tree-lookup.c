// CD, Splay: a number looked for in a binary tree of up to 1,000 nodes. One step: one search, about ten nodes.
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct T {
    long k;
    struct T *l, *r;
} T;

static T *ins(T *t, long k) {
    if (!t) {
        t = calloc(1, sizeof(T));
        t->k = k;
        return t;
    }
    if (k < t->k)
        t->l = ins(t->l, k);
    else
        t->r = ins(t->r, k);
    return t;
}

double run(long n) {
    T *t = 0;
    long x = 7, s = 0;
    for (int i = 0; i < 1000; i++) {
        x = (x * 1103 + 12345) % 65536;
        t = ins(t, x);
    }
    for (long i = 0; i < n; i++) {
        x = (x * 1103 + 12345) % 65536;
        T *c = t;
        while (c) {
            if (x == c->k) {
                s++;
                break;
            }
            c = x < c->k ? c->l : c->r;
        }
    }
    return s;
}

int main(int c, char **v) { printf("%.0f\n", floor(run(atol(v[1])))); }
