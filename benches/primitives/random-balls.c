// Bounce: a 16-bit random generator fills 100 balls into a list. One step: one ball, four numbers from the generator.
#include <stdio.h>
#include <stdlib.h>

typedef struct {
    long x, y, vx, vy;
} Ball;

static long seed;

static long next(void) {
    seed = (seed * 1309 + 13849) & 65535;
    return seed;
}

int main(int argc, char **argv) {
    static Ball balls[100];
    long sum = 0;
    for (long r = 0, n = atol(argv[1]); r < n; r++) {
        seed = 74755;
        for (int i = 0; i < 100; i++) {
            Ball *b = &balls[i];
            b->x = next() % 500;
            b->y = next() % 500;
            b->vx = next() % 300 - 150;
            b->vy = next() % 300 - 150;
            sum += b->x + b->y + b->vx + b->vy;
        }
    }
    printf("%ld\n", sum);
}
