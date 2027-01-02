// A number for the function and a switch over the four, flags in one word.
#include <stdio.h>
#include <stdlib.h>
typedef struct K { struct K *link; long kind; } K;
typedef struct T { struct T *link; K *input; K *pending; long count, control; int fn, ready; } T;
int main(int c, char **v) {
    T *first = 0;
    for (long i = 1; i <= 60; i++) {
        K *k = 0;
        if (i % 3) { k = malloc(sizeof *k); *k = (K){0, i % 7}; }
        T *t = malloc(sizeof *t);
        *t = (T){first, k, 0, i, i * 2 + 1, i % 4, k != 0};
        first = t;
    }
    long n = 0;
    for (long r = atol(v[1]); r > 0; r--)
        for (T *t = first; t; t = t->link) {
            K *m = 0;
            if (t->ready) { m = t->input; t->input = m->link; if (!t->input) t->ready = 0; }
            switch (t->fn) {
            case 0: t->count++; break;
            case 1: if (m) { t->pending = m; t->count += m->kind; } break;
            case 2: t->control = t->control * 5 % 64; if (t->control % 2 == 0) m = 0; break;
            default: t->count--; m = 0;
            }
            if (m) { n += m->kind; m->link = 0; t->input = m; t->ready = 1; }
        }
    printf("%ld\n", n * 2 + first->count);
}
