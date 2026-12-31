// Richards: one held-bit boolean, with a proved nonnegative state range.
#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static int not_held(unsigned state) {
    if (state > 7) return 0;
    return (state & 4) == 0;
}

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    long n = strtol(argv[1], NULL, 10);
    if (n < 0) return 2;
    uint64_t sum = 0;
    for (long i = 0; i < n; i++) sum += not_held((unsigned)i & 7);
    printf("%" PRIu64 "\n", sum);
    return 0;
}
