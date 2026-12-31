// NBody: each body in a list moves by dt times its velocity. One step: one body.
#include <stdio.h>
#include <stdlib.h>

typedef struct {
    double x, y, z, vx, vy, vz;
} Body;

int main(int argc, char **argv) {
    const double days = 365.24, dt = 0.01;
    static const double raw[5][6] = {
        {0.0, 0.0, 0.0, 0.0, 0.0, 0.0},
        {4.8414314424647209, -1.16032004402742839, -0.103622044471123109, 0.00166007664274403694, 0.00769901118419740425, -0.0000690460016972063023},
        {8.34336671824457987, 4.12479856412430479, -0.403523417114321381, -0.00276742510726862411, 0.00499852801234917238, 0.0000230417297573763929},
        {12.894369562139131, -15.1111514016986312, -0.223307578892655734, 0.00296460137564761618, 0.0023784717395948095, -0.0000296589568540237556},
        {15.3796971148509165, -25.9193146099879641, 0.179258772950371181, 0.00268067772490389322, 0.00162824170038242295, -0.000095159225451971587},
    };
    Body bodies[5];
    for (int i = 0; i < 5; i++)
        bodies[i] = (Body){raw[i][0], raw[i][1], raw[i][2], raw[i][3] * days, raw[i][4] * days, raw[i][5] * days};
    for (long r = 0, n = atol(argv[1]); r < n; r++)
        for (int i = 0; i < 5; i++) {
            Body *b = &bodies[i];
            b->x = b->x + dt * b->vx;
            b->y = b->y + dt * b->vy;
            b->z = b->z + dt * b->vz;
        }
    double sum = 0;
    for (int i = 0; i < 5; i++) sum = sum + bodies[i].x + bodies[i].y + bodies[i].z;
    printf("%.17g\n", sum);
}
