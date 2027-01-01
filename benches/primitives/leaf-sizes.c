// Storage leaf tables and size sequence from the stock SOM 16-bit generator.
#include <stdio.h>
#include <stdlib.h>
typedef struct { int n; } Leaf;
int main(int argc, char **argv) {
    long rounds = atol(argv[1]);
    long total = 0, final = 0;
    Leaf leaves[4096];
    for (long r = 0; r < rounds; r++) {
        unsigned long random = 74755;
        for (int i = 0; i < 4096; i++) {
            random = (random * 1309 + 13849) & 65535;
            leaves[i].n = (int)(random % 10) + 1;
        }
        for (int i = 0; i < 4096; i++) total += leaves[i].n;
        final = (long)random;
        __asm__ volatile("" : : "r"(leaves) : "memory");
    }
    printf("%ld\n", total * 65536 + final);
}
