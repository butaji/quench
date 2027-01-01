// Read every dense Vector storage element once per round.
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    static long storage[1000];
    for (long i = 0; i < 1000; i++) storage[i] = i + 1;
    long sum = 0;
    for (long round = atol(argv[1]); round > 0; round--) {
        for (long i = 0; i < 1000; i++) sum += storage[i];
        __asm__ volatile("" : : "r"(storage) : "memory");
    }
    printf("%ld\n", sum);
}
