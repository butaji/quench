// One step: a multiply, a rotation and a xor, each on the last one's result.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    uint32_t s = 17;
    for (uint32_t i = 0; i < n; i++) {
        s *= 0x01000193;
        s = (s << 13 | s >> 19) ^ i;
    }
    printf("%d\n", (int)s);
}
