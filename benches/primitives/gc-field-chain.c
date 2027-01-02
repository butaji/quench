// A list of 1000 objects, walked round and round. One step: a field added, the next object followed.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
typedef struct P { const void *class; uint32_t x; struct P *n; } P;
static P arena[1000], *top = arena;
__attribute__((noinline)) static P *make(uint32_t x, P *next) {
    *top = (P){"p", x, next};
    return top++;
}
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    P *r = 0;
    for (uint32_t k = 0; k < 1000; k++) r = make(k, r);
    __asm__ volatile("" : : : "memory");
    P *h = r;
    uint32_t s = 0;
    for (uint32_t i = 0; i < n; i++) {
        s += r->x;
        r = r->n;
        if (!r) r = h;
    }
    printf("%d\n", (int)s);
}
