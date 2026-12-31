// Queens: eight queens, with row and both diagonals marked in lists of truth values. One step: one place asked.
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static unsigned char fr[9], mx[17], mn[17];
static long qr[9];

static int place(long c) {
    for (long r = 1; r <= 8; r++)
        if (fr[r] & mx[c + r] & mn[c - r + 8]) {
            qr[r] = c;
            fr[r] = mx[c + r] = mn[c - r + 8] = 0;
            if (c == 8) return 1;
            if (place(c + 1)) return 1;
            fr[r] = mx[c + r] = mn[c - r + 8] = 1;
        }
    return 0;
}

double run(long n) {
    long s = 0;
    for (long r = 0; r < n; r++) {
        memset(fr, 1, 9);
        memset(mx, 1, 17);
        memset(mn, 1, 17);
        if (place(1)) s += qr[1];
    }
    return s;
}

int main(int c, char **v) { printf("%.0f\n", floor(run(atol(v[1])))); }
