// One step: a method found in the object's table and called with the object.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
typedef struct O O;
typedef struct { uint32_t (*m)(O *, uint32_t); } Table;
struct O { const Table *table; uint32_t y; };
__attribute__((noinline)) static uint32_t m(O *o, uint32_t x) { return x + o->y; }
static Table table = {m};
static O object;
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    object = (O){&table, 3};
    O *r = &object;
    uint32_t s = 0;
    for (uint32_t i = 0; i < n; i++) {
        __asm__ volatile("" : "+r"(r) : : "memory");      // an object of unknown class
        s = r->table->m(r, s);
    }
    printf("%d\n", (int)s);
}
