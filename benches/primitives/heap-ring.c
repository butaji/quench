// Retain a bounded ring of cells and read each displaced cell before overwrite.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

#define CAPACITY (1 << 14)
#define VALUE_MOD 100003
#define SUM_MOD 1000000007

typedef struct { uint64_t a, b, c; } Cell;
static Cell ring[CAPACITY];

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    uint64_t rounds = strtoull(argv[1], NULL, 10), sum = 0;
    for (uint64_t i = 0; i < rounds; i++) {
        uint64_t at = i % CAPACITY;
        Cell old = ring[at];
        uint64_t a = (((i >= CAPACITY) ? old.a : i % VALUE_MOD) + i) % VALUE_MOD;
        uint64_t b = (old.b + a + 3) % VALUE_MOD;
        uint64_t c = (old.c + b + 7) % VALUE_MOD;
        ring[at] = (Cell){a, b, c};
        sum = (sum * 17 + a + 3 * b + 5 * c) % SUM_MOD;
    }
    printf("%llu\n", (unsigned long long)sum);
}
