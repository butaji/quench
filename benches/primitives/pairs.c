#include <stdio.h>
#include <stdlib.h>

typedef struct {
    int x;
    int y;
    int z;
} Point;

int main(int argc, char **argv) {
    long rounds = argc > 1 ? strtol(argv[1], NULL, 10) : 0;
    long long checksum = 0;
    for (long round = 0; round < rounds; ++round) {
        Point *points = malloc(16 * sizeof(*points));
        if (points == NULL) return 2;
        int a = (int)(round % 97);
        int b = (int)(round % 89);
        int c = (int)(round % 101);
        for (int i = 0; i < 16; ++i) {
            points[i].x = (i * 17 + a * 3) % 97 - 48;
            points[i].y = (i * i * 5 + b * 7) % 89 - 44;
            points[i].z = (i * 11 + c * c * 3) % 101 - 50;
        }
        for (int i = 0; i < 16; ++i) {
            for (int j = i + 1; j < 16; ++j) {
                int dx = points[i].x - points[j].x;
                int dy = points[i].y - points[j].y;
                int dz = points[i].z - points[j].z;
                checksum += dx * dx + dy * dy + dz * dz;
            }
        }
        free(points);
    }
    printf("%lld\n", checksum);
    return 0;
}
