#include <stdio.h>
#include <stdlib.h>

// Each choice fills one column and shifts the attacked diagonals one row.
static unsigned search(unsigned columns, unsigned left, unsigned right) {
    if (columns == 255) return 1;
    unsigned free = 255 & ~(columns | left | right);
    unsigned count = 0;
    while (free) {
        unsigned bit = free & -free;
        free -= bit;
        count += search(columns | bit, (left | bit) << 1, (right | bit) >> 1);
    }
    return count;
}

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    int rounds = atoi(argv[1]);
    long long sum = 0;
    for (int r = 0; r < rounds; ++r) {
        unsigned first = 1u << (r % 8);
        sum += search(first, first << 1, first >> 1);
    }
    printf("%lld\n", sum);
}
