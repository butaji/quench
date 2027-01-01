// Advance the first/last indexes while keeping a bounded Vector span.
#include <stdio.h>
#include <stdlib.h>

typedef struct { long first_idx, last_idx; } Vector;

int main(int argc, char **argv) {
    long sum = 0;
    for (long round = atol(argv[1]); round > 0; round--) {
        Vector v = {1, 1};
        for (long i = 0; i < 1000; i++) {
            if (v.last_idx - v.first_idx < 32) v.last_idx++;
            else v.first_idx++;
            sum += 3 * v.first_idx + v.last_idx;
        }
    }
    printf("%ld\n", sum);
}
