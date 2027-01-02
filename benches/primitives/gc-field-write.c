// One step: a field of an object read, added to and written. The module answers 0.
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
    uint32_t x = r->x;
    for (uint32_t i = 0; i < n; i++) {
        x += i;
        *(volatile uint32_t *)&r->x = x;      // what was read is what was last written
    }
    puts("0");
}
