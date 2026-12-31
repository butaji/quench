// Contiguous tagged objects and a closed switch for four method bodies.
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct {
    long a;
    unsigned tag;
} S;

double run(long n) {
    S t[65];
    for (long i = 1; i <= 64; i++) {
        t[i].a = i;
        t[i].tag = (i * 7 + i / 5) % 4;
    }
    long x = 1;
    for (long r = 0; r < n; r++)
        for (long i = 1; i <= 64; i++) {
            S *s = &t[i];
            switch (s->tag) {
            case 0:
                x += s->a;
                break;
            case 1:
                x -= s->a;
                break;
            case 2: {
                long v = x * 3 % 1021;
                x = v < 0 ? v + 1021 : v;
                break;
            }
            case 3: {
                long v = x % 7;
                s->a = v < 0 ? v + 7 : v;
                break;
            }
            }
        }
    return x;
}

int main(int c, char **v) { printf("%.0f\n", floor(run(atol(v[1])))); }
