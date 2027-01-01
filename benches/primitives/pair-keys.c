// The same tree and the same two comparisons, keys inside the nodes.
#include <stdio.h>
#include <stdlib.h>
typedef struct N { double x, y; long value; struct N *way[2]; } N;
static N *build(long lo, long hi) {
    if (lo > hi) return 0;
    long m = (lo + hi) / 2;
    N *n = malloc(sizeof *n);
    *n = (N){m / 16 * 2.0, m % 16 * 2.0, m, {build(lo, m - 1), build(m + 1, hi)}};
    return n;
}
int main(int c, char **v) {
    N *root = build(0, 255);
    long sum = 0;
    for (long r = atol(v[1]); r > 0; r--)
        for (long i = 0; i < 64; i++) {
            double x = (i * 7 % 17) * 2.0, y = (i * 5 % 16) * 2.0;
            for (N *n = root; n;) {
                if (x != n->x) n = n->way[x > n->x];
                else if (y != n->y) n = n->way[y > n->y];
                else { sum += n->value; break; }
            }
        }
    printf("%ld\n", sum);
}
