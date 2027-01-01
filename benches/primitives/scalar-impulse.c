#include <stdio.h>
#include <stdlib.h>

typedef struct {
    double x, mass, v;
} Body;

static void sweep(Body *b, double mag) {
    for (int i = 0; i < 8; ++i) {
        Body *a = &b[i], *p = &b[(i + 1) % 8];
        double dx = a->x - p->x;
        a->v = a->v - dx * p->mass * mag;
        p->v = p->v + dx * a->mass * mag;
    }
}

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    unsigned n = (unsigned)strtoul(argv[1], NULL, 10);
    Body b[8];
    for (int i = 1; i <= 8; ++i) {
        b[i - 1] = (Body){(2.0 * i + 1) / 16, (9.0 + 2 * i) / 32, (2.0 * i + 1) / 32};
    }
    for (unsigned i = 0; i < n; ++i) sweep(b, 0.5);
    double sum = 0;
    for (int i = 1; i <= 8; ++i) sum += i * 512 * b[i - 1].v;
    printf("%.0f\n", sum);
}
