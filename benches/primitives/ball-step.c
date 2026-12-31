// Bounce: a ball moves and turns at the walls. One step: one ball.
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct {
    long x, y, vx, vy;
} B;

static int step(B *b) {
    int r = 0;
    b->x += b->vx;
    b->y += b->vy;
    if (b->x > 500) {
        b->x = 500;
        b->vx = -labs(b->vx);
        r = 1;
    }
    if (b->x < 0) {
        b->x = 0;
        b->vx = labs(b->vx);
        r = 1;
    }
    if (b->y > 500) {
        b->y = 500;
        b->vy = -labs(b->vy);
        r = 1;
    }
    if (b->y < 0) {
        b->y = 0;
        b->vy = labs(b->vy);
        r = 1;
    }
    return r;
}

double run(long n) {
    B *t[101];
    long s = 0;
    for (long i = 1; i <= 100; i++) {
        t[i] = malloc(sizeof(B));
        *t[i] = (B){i * 37 % 500, i * 91 % 500, i * 53 % 300 - 150, i * 71 % 300 - 150};
    }
    for (long i = 0; i < n; i++)
        for (long j = 1; j <= 100; j++) s += step(t[j]);
    return s;
}

int main(int c, char **v) { printf("%.0f\n", floor(run(atol(v[1])))); }
