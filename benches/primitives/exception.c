// One step: a call that "throws" on odd rounds, and the catch. The quickest way is a second value returned.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
typedef struct { uint32_t thrown, payload; } Result;
__attribute__((noinline)) static Result t(uint32_t x) {
    __asm__ volatile("");
    return (Result){x & 1, x};
}
int main(int c, char **v) {
    (void)c;
    uint32_t n = atol(v[1]);
    uint32_t s = 0;
    for (uint32_t i = 0; i < n; i++) {
        Result r = t(i);
        s += __builtin_expect(r.thrown, 0) ? r.payload : 1;
    }
    printf("%d\n", (int)s);
}
