// List: which of two linked lists is shorter. One step: one link of both.
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct E {
    long v;
    struct E *next;
} E;

static E *mk(long l) {
    if (!l) return 0;
    E *e = malloc(16);
    e->v = l;
    e->next = mk(l - 1);
    return e;
}

double run(long n) {
    E *x = mk(1000), *y = mk(1000);
    long s = 0;
    for (long i = 0; i < n; i++) {
        E *a = x, *b = y;
        int r = 0;
        while (b) {
            if (!a) {
                r = 1;
                break;
            }
            a = a->next;
            b = b->next;
        }
        __asm__ volatile("" ::"r"(x), "r"(y) : "memory");
        s += !r;
    }
    return s;
}

int main(int c, char **v) { printf("%.0f\n", floor(run(atol(v[1])))); }
