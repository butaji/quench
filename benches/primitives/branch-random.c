// A xorshift step, then a branch on one of its bits. One step: both.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    uint32_t s = 1;
    for (uint32_t i = 0; i < n; i++) {
        s ^= s << 13;
        s ^= s >> 17;
        s = s & 64 ? s + 77 : (s << 1) ^ 9;
    }
    printf("%d\n", (int)s);
}
