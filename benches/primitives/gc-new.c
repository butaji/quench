// One step: an object made in a nursery of 32 KB, which starts again when full, and kept in a global.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
typedef struct { uint32_t class, x; uint64_t n; } P;
static P nursery[2048], *g;
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    P *top = nursery;
    for (uint32_t i = 0; i < n; i++) {
        if (__builtin_expect(top == nursery + 2048, 0)) top = nursery;
        *top = (P){1, i, 0};
        g = top++;
        __asm__ volatile("" : : : "memory");
    }
    printf("%d\n", (int)g->x);
}
