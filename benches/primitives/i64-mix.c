// One step: two shifted xors and a multiply of 64 bits.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    uint64_t y = 88172645463325252u;
    for (uint32_t i = 0; i < n; i++) {
        y ^= y << 13;
        y ^= y >> 7;
        y *= 0x2545F4914F6CDD1Du;
    }
    printf("%d\n", (int)y);
}
