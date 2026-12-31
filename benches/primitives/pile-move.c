// Towers: 13 disks from pile to pile, piles are linked lists that check the size. One step: one move with its call.
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct D {
    long size;
    struct D *next;
} D;

static D *p[4], d[14];
static long mv;

static void push(D *e, long i) {
    D *t = p[i];
    if (t && e->size >= t->size) abort();
    e->next = t;
    p[i] = e;
}

static D *pop(long i) {
    D *t = p[i];
    if (!t) abort();
    p[i] = t->next;
    t->next = 0;
    return t;
}

static void move(long n, long a, long b) {
    if (n == 1) {
        push(pop(a), b);
        mv++;
        return;
    }
    long o = 6 - a - b;
    move(n - 1, a, o);
    push(pop(a), b);
    mv++;
    move(n - 1, o, b);
}

double run(long n) {
    long s = 0;
    for (long i = 0; i < n; i++) {
        p[1] = p[2] = p[3] = 0;
        for (long j = 13; j; j--) {
            d[j].size = j;
            push(d + j, 1);
        }
        mv = 0;
        move(13, 1, 2);
        s += mv;
    }
    return s;
}

int main(int c, char **v) { printf("%.0f\n", floor(run(atol(v[1])))); }
