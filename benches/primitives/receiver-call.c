#include <stdio.h>
#include <stdlib.h>

typedef struct { int bias; } Step;

static inline int next(const Step *step, int x, int j) {
    return (x * 33 + step->bias + j) % 1000003;
}

int main(int argc, char **argv) {
    (void)argc;
    Step step = {17};
    int x = 1;
    long rounds = atol(argv[1]);
    for (long r = 0; r < rounds; r++)
        for (int j = 0; j < 64; j++) x = next(&step, x, j);
    printf("%d\n", x);
}
