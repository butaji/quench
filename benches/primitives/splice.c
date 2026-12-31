#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    const char source[] = "0123456789abcdefghijklmnopqrstuvwxyz";
    const unsigned lengths[] = {7, 8, 9, 15, 16, 17, 31, 32};
    char out[40];
    uint64_t sum = 0;
    int rounds = atoi(argv[1]);
    for (int r = 0; r < rounds; ++r) {
        unsigned n = lengths[r & 7];
        memcpy(out, "item:", 5);
        memcpy(out + 5, source + (r & 3), n);
        sum += n + 5 + out[r % (n + 5)];
    }
    printf("%" PRIu64 "\n", sum);
}
