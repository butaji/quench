// The ways' constants are worked out once per way; the bounds are products with 1/v, x decides first.
#include <stdio.h>
#include <stdlib.h>
#include <math.h>
typedef struct { double x, y; } P;
int main(int c, char **v) {
    static P one[65], two[65], cell[600];
    for (long i = 1; i <= 64; i++) {
        double x = 20.0 + i * 13 % 900, y = 20.0 + i * 29 % 900;
        one[i] = (P){x, y};
        two[i] = (P){x + (i % 7 - 3) * 1.5, y + (i % 5 - 2) * 2.5};
        for (long k = 0; k < 9; k++) cell[i * 9 - 8 + k] = (P){x - fmod(x, 2) + (k % 3 - 1) * 2, y - fmod(y, 2) + (k / 3 - 1) * 2};
    }
    long n = 0;
    for (long r = atol(v[1]); r > 0; r--)
        for (long i = 1; i <= 64; i++) {
            double x0 = one[i].x, y0 = one[i].y, xv = two[i].x - x0, yv = two[i].y - y0;
            for (long k = i * 9 - 8; k <= i * 9; k++) {
                double x = cell[k].x - x0, y = cell[k].y - y0;
                if (cell[k].x > 1000 || cell[k].x < 0 || cell[k].y > 1000 || cell[k].y < 0) continue;
                double a = x - 0.5, b = x + 2.5, e = y - 0.5, f = y + 2.5;
                if (xv == 0) { if (a > 0 || x + 2.5 < 0) continue; }
                if (yv == 0) { if (e > 0 || y + 2.5 < 0) continue; }
                double la = a / xv, lb = b / xv;
                if (xv < 0) { double t = la; la = lb; lb = t; }
                if (xv != 0 && (la > 1 || lb < 0)) continue;
                double le = e / yv, lf = f / yv;
                if (yv < 0) { double t = le; le = lf; lf = t; }
                if (yv != 0 && (le > 1 || lf < 0)) continue;
                n += xv == 0 || yv == 0 || (le <= lb && la <= lf);
            }
        }
    printf("%ld\n", n);
}
