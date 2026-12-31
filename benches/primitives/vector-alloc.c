// CD, RayTrace: a sum and a product of vectors, each a new object. One step: both. C keeps them in registers.
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct {
    double x, y, z;
} V;

double run(long n) {
    V p = {0.5, 1.5, 2.5}, v = {0.1, 0.2, 0.3};
    for (long i = 0; i < n; i++) {
        p.x = (p.x + v.x) * 0.999;
        p.y = (p.y + v.y) * 0.999;
        p.z = (p.z + v.z) * 0.999;
    }
    return floor(p.x * 1000);
}

int main(int c, char **v) { printf("%.0f\n", floor(run(atol(v[1])))); }
