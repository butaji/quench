// NBody: the forces between five bodies. One step: one pair.
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct {
    double x, y, z, vx, vy, vz, m;
} B;

double run(long n) {
    B b[6] = {0};
    for (long i = 1; i <= 5; i++)
        b[i] = (B){i * 1.7, i * i * 0.9, i * 0.3 - 1.1, 0, 0, 0, i * 0.01};
    for (long r = 0; r < n; r++)
        for (int i = 1; i <= 5; i++) {
            B *a = &b[i];
            for (int j = i + 1; j <= 5; j++) {
                B *c = &b[j];
                double dx = a->x - c->x, dy = a->y - c->y, dz = a->z - c->z, d = dx * dx + dy * dy + dz * dz,
                       m = 0.0001 / (d * sqrt(d));
                a->vx -= dx * c->m * m;
                a->vy -= dy * c->m * m;
                a->vz -= dz * c->m * m;
                c->vx += dx * a->m * m;
                c->vy += dy * a->m * m;
                c->vz += dz * a->m * m;
            }
        }
    // Keep every body's velocity update observable in this focused kernel.
    __asm__ volatile("" : : "m"(b));
    return floor(b[1].vx * 1e6);
}

int main(int c, char **v) { printf("%.0f\n", floor(run(atol(v[1])))); }
