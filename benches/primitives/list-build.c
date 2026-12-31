// List, Storage: a linked list of 1,000 nodes, made from its end. One step: one node. C takes nodes from one block and frees none.
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct E {
    long v;
    struct E *next;
} E;

static char pool[1 << 20];
static char *top;

static E *mk(long l) {
    if (!l) return 0;
    E *e = (E *)top;
    top += 16;
    e->v = l;
    e->next = mk(l - 1);
    return e;
}

double run(long n) {
    long s = 0;
    for (long i = 0; i < n; i++) {
        top = pool;
        s += mk(1000)->v;
        __asm__ volatile("" ::"r"(pool) : "memory");
    }
    return s;
}

int main(int c, char **v) { printf("%.0f\n", floor(run(atol(v[1])))); }
