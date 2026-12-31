#include <stdio.h>
#include <stdlib.h>

// One Mandelbrot orbit per round. Coprime row and column periods sample the plane.
int main(int argc, char **argv) {
    if (argc != 2) return 2;
    int rounds = atoi(argv[1]);
    long long sum = 0;
    for (int r = 0; r < rounds; ++r) {
        double cr = (r % 512) / 256.0 - 1.5;
        double ci = ((r % 511) * 71 % 511) / 256.0 - 1.0;
        double x = 0.0, y = 0.0, xx = 0.0, yy = 0.0;
        int steps = 0;
        while (steps < 50) {
            if (xx + yy > 4.0) break;
            y = 2.0 * x * y + ci;
            x = xx - yy + cr;
            xx = x * x;
            yy = y * y;
            ++steps;
        }
        sum += steps;
    }
    printf("%lld\n", sum);
}
