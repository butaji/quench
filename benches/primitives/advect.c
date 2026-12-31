/*
 * Copyright 2012 the V8 project authors. All rights reserved.
 * Copyright 2009 Oliver Hunt <http://nerget.com>.
 *
 * Permission is hereby granted, free of charge, to any person obtaining a
 * copy of this software and associated documentation files (the "Software"),
 * to deal in the Software without restriction, including without limitation
 * the rights to use, copy, modify, merge, publish, distribute, sublicense,
 * and/or sell copies of the Software, and to permit persons to whom the
 * Software is furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice shall be included in
 * all copies or substantial portions of the Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 * IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 * FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
 * AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 * LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
 * FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS
 * IN THE SOFTWARE.
 */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

enum { width = 128, height = 128, stride = width + 2, size = stride * (height + 2), banks = 4 };
static double out[size], source[banks][size], u[banks][size], v[banks][size];

static void set_bnd(int b, double *x) {
    if (b == 1) {
        int i;
        for (i = 1; i <= width; ++i) {
            x[i] = x[i + stride];
            x[i + (height + 1) * stride] = x[i + height * stride];
        }
        for (int j = 1; i <= height; ++i) {
            x[j * stride] = -x[1 + j * stride];
            x[(width + 1) + j * stride] = -x[width + j * stride];
        }
    } else if (b == 2) {
        for (int i = 1; i <= width; ++i) {
            x[i] = -x[i + stride];
            x[i + (height + 1) * stride] = -x[i + height * stride];
        }
        for (int j = 1; j <= height; ++j) {
            x[j * stride] = x[1 + j * stride];
            x[(width + 1) + j * stride] = x[width + j * stride];
        }
    } else {
        for (int i = 1; i <= width; ++i) {
            x[i] = x[i + stride];
            x[i + (height + 1) * stride] = x[i + height * stride];
        }
        for (int j = 1; j <= height; ++j) {
            x[j * stride] = x[1 + j * stride];
            x[(width + 1) + j * stride] = x[width + j * stride];
        }
    }
    int edge = (height + 1) * stride;
    x[0] = 0.5 * (x[1] + x[stride]);
    x[edge] = 0.5 * (x[1 + edge] + x[height * stride]);
    x[width + 1] = 0.5 * (x[width] + x[width + 1 + stride]);
    x[width + 1 + edge] = 0.5 * (x[width + edge] + x[width + 1 + height * stride]);
}

static void advect(double *d, const double *d0, const double *vel_u, const double *vel_v) {
    const double wdt0 = 0.1 * width;
    const double hdt0 = 0.1 * height;
    const double wp5 = width + 0.5;
    const double hp5 = height + 0.5;
    for (int j = 1; j <= height; ++j) {
        int pos = j * stride;
        for (int i = 1; i <= width; ++i) {
            const double raw_x = i - wdt0 * vel_u[++pos];
            const double raw_y = j - hdt0 * vel_v[pos];
            const double x = raw_x < 0.5 ? 0.5 : (raw_x > wp5 ? wp5 : raw_x);
            const int i0 = (int)x;
            const int i1 = i0 + 1;
            const double y = raw_y < 0.5 ? 0.5 : (raw_y > hp5 ? hp5 : raw_y);
            const int j0 = (int)y;
            const int j1 = j0 + 1;
            const double s1 = x - i0, s0 = 1 - s1;
            const double t1 = y - j0, t0 = 1 - t1;
            const int row1 = j0 * stride, row2 = j1 * stride;
            d[pos] = s0 * (t0 * d0[i0 + row1] + t1 * d0[i0 + row2]) +
                     s1 * (t0 * d0[i1 + row1] + t1 * d0[i1 + row2]);
        }
    }
    set_bnd(0, d);
}

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    const int rounds = atoi(argv[1]);
    if (rounds < 0) return 2;
    for (int b = 0; b < banks; ++b)
        for (int y0 = 0; y0 < height + 2; ++y0)
            for (int x0 = 0; x0 < width + 2; ++x0) {
                const int at = x0 + y0 * stride;
                source[b][at] = ((17 * x0 + 31 * y0 + 13 * b) % 251) / 256.0;
                u[b][at] = ((3 * x0 + 5 * y0 + 7 * b) % 17 - 8) / 64.0;
                v[b][at] = ((5 * x0 + 2 * y0 + 11 * b) % 19 - 9) / 64.0;
            }
    long long sum = 0;
    for (int r = 0; r < rounds; ++r) {
        const int bank = r % banks;
        advect(out, source[bank], u[bank], v[bank]);
        const int at = (r % width + 1) + ((r / width) % height + 1) * stride;
        sum += (long long)floor(out[at] * 1000000 + 0.5);
    }
    printf("%lld\n", sum);
    return 0;
}
