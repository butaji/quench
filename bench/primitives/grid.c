#include <stdio.h>
#include <stdlib.h>

// One round is a row-major Gauss-Seidel sweep over 32 x 32 interior cells.
// A changing left boundary keeps the pressure field moving after warmup.
int main(int argc, char **argv) {
    if (argc != 2) return 1;
    int rounds = atoi(argv[1]);
    enum { stride = 34, size = stride * stride };
    double pressure[size], source[size];
    int seed = rounds % 251;
    for (int i = 0; i < size; ++i) {
        pressure[i] = ((17 * i + seed) & 255) / 256.0;
        source[i] = ((31 * i + seed) & 255) / 32768.0;
    }
    for (int step = 0; step < rounds; ++step) {
        for (int y = 1; y < stride - 1; ++y) {
            int row = y * stride;
            double left = ((step ^ y) & 255) / 256.0;
            pressure[row] = left;
            for (int k = row + 1; k < row + stride - 1; ++k) {
                double neighbors = left + pressure[k + 1] + pressure[k - stride] + pressure[k + stride];
                left = (source[k] + neighbors) * 0.25;
                pressure[k] = left;
            }
        }
    }
    double sum = 0;
    for (int i = 0; i < size; ++i) sum += pressure[i];
    printf("%d\n", (int)(sum * 65536));
    return 0;
}
