#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    const char *input[] = {"first,last,email,city", "no separator", ",a,,,b,,,c,",
                           "0123456789abcdef,0123456789abcdef,0123456789abcdef"};
    char out[64];
    unsigned sum = 0;
    int rounds = atoi(argv[1]);
    for (int r = 0; r < rounds; ++r) {
        const char *s = input[r & 3];
        unsigned n = 0;
        while (*s) {
            out[n] = *s;
            n += *s++ != ',';
        }
        sum += n + out[r % n];
    }
    printf("%u\n", sum);
}
