// One step: x += w + 2 * (the products of x's and w's low 32-bit lanes), then w = (x ^ w) rotated right by 16.
// Both lanes in scalar registers: a shorter chain than pmuludq's, which first has to widen both halves.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <x86intrin.h>
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    uint64_t x0 = 7, x1 = 9, w0 = 0x123456789, w1 = 0x987654321;
    for (uint32_t i = 0; i < n; i++) {
        uint64_t p0 = (uint64_t)(uint32_t)x0 * (uint32_t)w0, p1 = (x0 >> 32) * (w0 >> 32);
        x0 += w0 + 2 * p0;
        x1 += w1 + 2 * p1;
        w0 = __rorq(x0 ^ w0, 16);
        w1 = __rorq(x1 ^ w1, 16);
    }
    printf("%d\n", (int)x0);
}
