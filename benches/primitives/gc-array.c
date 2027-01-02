// An array of 1024 ints. One step: an element read at i, and one written where the sum points. Two steps at a time, both
// elements read before the first write, which is put right if it hit the second: no read waits for an earlier address.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
static uint32_t a[1024];
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    for (int k = 0; k < 1024; k++) a[k] = 3;
    __asm__ volatile("" : : "r"(a) : "memory");
    uint32_t s = 0, i = 0;
    for (; i + 1 < n; i += 2) {
        uint32_t x = a[i & 1023], y = a[(i + 1) & 1023];
        s += x;
        a[s & 1023] = i;
        if (__builtin_expect((s & 1023) == ((i + 1) & 1023), 0)) y = i;
        s += y;
        a[s & 1023] = i + 1;
    }
    if (i < n) {
        s += a[i & 1023];
        a[s & 1023] = i;
    }
    printf("%d\n", (int)s);
}
