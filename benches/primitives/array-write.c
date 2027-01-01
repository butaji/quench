#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
#ifdef FORCE_STORES
    /* Diagnostic only: force all four writes to remain observable. */
    volatile int64_t t[4] = {1, 2, 3, 4};
#else
    int64_t t[4] = {1, 2, 3, 4};
#endif
    const int64_t k = 1;
    int64_t n = argc > 1 ? strtoll(argv[1], NULL, 10) : 200000;
    for (int64_t i = 1; i <= n; ++i) {
        t[k] = i;
        t[k] = i;
        t[k] = i;
        t[k] = i;
    }
    printf("%" PRId64 "\n", t[1]);
}
