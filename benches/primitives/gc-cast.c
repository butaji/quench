// One step: a check that the object is of class q, then a field of q read.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
typedef struct Class { const struct Class *super; } Class;
typedef struct P { const Class *class; int x; struct P *n; } P;
typedef struct { P p; int y; } Q;
static const Class p_class = {0}, q_class = {&p_class};
static Q arena;
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    arena = (Q){{&q_class, 1, 0}, 3};
    P *r = &arena.p;
    uint32_t s = 0;
    for (uint32_t i = 0; i < n; i++) {
        __asm__ volatile("" : "+r"(r) : : "memory");      // an object of unknown class
        if (__builtin_expect(r->class != &q_class, 0)) abort();      // q has no subclasses
        s += ((Q *)r)->y;
    }
    printf("%d\n", (int)s);
}
