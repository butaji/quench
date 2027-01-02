// An interpreter, threaded: one step loads the next code, jumps through a table and does a small operation.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static _Alignas(64) uint8_t mem[131072];
static const uint8_t code[256] = {
    4, 2, 8, 3, 15, 14, 15, 12, 6, 3, 15, 0, 12, 13, 0, 14, 8, 7, 3, 10, 0, 0, 0, 0, 12, 6, 13, 0, 7, 14, 15, 7,
    11, 7, 7, 14, 9, 0, 13, 3, 5, 9, 3, 10, 13, 6, 9, 9, 15, 12, 1, 15, 7, 12, 13, 5, 11, 11, 2, 14, 3, 5, 12, 11,
    15, 0, 15, 1, 9, 12, 5, 5, 7, 0, 6, 7, 12, 11, 11, 14, 8, 0, 12, 4, 6, 13, 1, 15, 11, 6, 13, 15, 11, 13, 11, 0,
    10, 14, 0, 7, 5, 5, 2, 8, 1, 2, 2, 0, 14, 0, 8, 7, 8, 3, 5, 11, 9, 2, 5, 5, 8, 5, 8, 9, 14, 10, 15, 15,
    3, 0, 9, 12, 10, 13, 6, 8, 3, 8, 6, 13, 0, 7, 0, 12, 4, 1, 5, 14, 13, 7, 14, 7, 0, 12, 10, 13, 1, 9, 4, 6,
    1, 9, 2, 2, 9, 9, 5, 13, 8, 4, 0, 1, 6, 14, 5, 1, 12, 6, 11, 3, 6, 13, 6, 15, 3, 12, 9, 15, 0, 10, 12, 9,
    0, 5, 6, 10, 4, 10, 13, 6, 8, 3, 12, 11, 15, 7, 2, 1, 2, 4, 5, 5, 6, 8, 10, 8, 11, 10, 10, 3, 9, 7, 15, 4,
    3, 10, 1, 13, 2, 12, 4, 4, 10, 3, 12, 2, 7, 2, 8, 11, 9, 3, 14, 8, 3, 1, 9, 0, 0, 2, 13, 3, 1, 6, 7, 13,
};
#define NEXT do { if (++i >= n) goto done; goto *to[mem[i & 255]]; } while (0)
#define COUNT(k) (*(uint32_t *)(mem + 8192 + 1024 * (k) + (s & 252)) += i)
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    static const void *const to[16] = {&&op0, &&op1, &&op2,  &&op3,  &&op4,  &&op5,  &&op6,  &&op7,
                                       &&op8, &&op9, &&op10, &&op11, &&op12, &&op13, &&op14, &&op15};
    memcpy(mem, code, sizeof code);
    __asm__ volatile("" : : "r"(mem) : "memory");      // the contents are unknown from here
    uint32_t s = 0, i = 0;
    goto *to[mem[0]];
op0: s += 3; NEXT;
op1: s ^= i; NEXT;
op2: s *= 5; NEXT;
op3: s <<= 1; NEXT;
op4: s >>= 3; NEXT;
op5: s -= i; NEXT;
op6: s |= 64; NEXT;
op7: s = s << 7 | s >> 25; NEXT;
op8: COUNT(0); s += 3; NEXT;
op9: COUNT(1); s ^= i; NEXT;
op10: COUNT(2); s *= 5; NEXT;
op11: COUNT(3); s <<= 1; NEXT;
op12: COUNT(4); s >>= 3; NEXT;
op13: COUNT(5); s -= i; NEXT;
op14: COUNT(6); s |= 64; NEXT;
op15: COUNT(7); s = s << 7 | s >> 25; NEXT;
done:
    printf("%d\n", (int)s);
}
