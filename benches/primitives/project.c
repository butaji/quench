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

enum { width = 128, height = 128, stride = width + 2, size = stride * (height + 2), iterations = 20 };
static double u[size], v[size], p[size], div_field[size];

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
    const int edge = (height + 1) * stride;
    x[0] = 0.5 * (x[1] + x[stride]);
    x[edge] = 0.5 * (x[1 + edge] + x[height * stride]);
    x[width + 1] = 0.5 * (x[width] + x[width + 1 + stride]);
    x[width + 1 + edge] = 0.5 * (x[width + edge] + x[width + 1 + height * stride]);
}

static void lin_solve(double *x, const double *x0, double a, double c) {
    const double inv_c = 1 / c;
    for (int k = 0; k < iterations; ++k) {
        for (int j = 1; j <= height; ++j) {
            int last_row = (j - 1) * stride;
            int current = j * stride;
            int next_row = (j + 1) * stride;
            double last_x = x[current];
            ++current;
            for (int i = 1; i <= width; ++i, ++current, ++last_row, ++next_row)
                last_x = x[current] = (x0[current] + a * (last_x + x[current + 1] + x[last_row + 1] + x[next_row + 1])) * inv_c;
        }
        set_bnd(0, x);
    }
}

static void project() {
    const double h = -0.5 / sqrt((double)(width * height));
    for (int j = 1; j <= height; ++j) {
        const int row = j * stride;
        const int previous_row = (j - 1) * stride;
        int prev_value = row - 1;
        int current = row;
        int next_value = row + 1;
        const int next_row = (j + 1) * stride;
        for (int i = 1; i <= width; ++i) {
            ++current; ++next_value; ++prev_value;
            div_field[current] = h * (u[next_value] - u[prev_value] + v[next_row + i] - v[previous_row + i]);
            p[current] = 0;
        }
    }
    set_bnd(0, div_field);
    set_bnd(0, p);
    lin_solve(p, div_field, 1, 4);
    const double w_scale = 0.5 * width;
    const double h_scale = 0.5 * height;
    for (int j = 1; j <= height; ++j) {
        int prev_pos = j * stride - 1;
        int current_pos = j * stride;
        int next_pos = j * stride + 1;
        int prev_row = (j - 1) * stride;
        int current_row = j * stride;
        int next_row = (j + 1) * stride;
        for (int i = 1; i <= width; ++i) {
            ++current_pos; ++next_pos; ++prev_pos;
            ++current_row; ++next_row; ++prev_row;
            u[current_pos] -= w_scale * (p[next_pos] - p[prev_pos]);
            v[current_pos] -= h_scale * (p[next_row] - p[prev_row]);
        }
    }
    set_bnd(1, u);
    set_bnd(2, v);
}

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    const int rounds = atoi(argv[1]);
    if (rounds < 0) return 2;
    for (int y = 0; y < height + 2; ++y)
        for (int x = 0; x < width + 2; ++x) {
            const int at = x + y * stride;
            u[at] = ((3 * x + 7 * y) % 31 - 15) / 64.0;
            v[at] = ((11 * x + 5 * y) % 37 - 18) / 64.0;
        }
    long long sum = 0;
    for (int r = 0; r < rounds; ++r) {
        project();
        const int x = (r % width) + 1;
        const int y = ((r / width) % height) + 1;
        const int at = x + y * stride;
        sum += (long long)floor(u[at] * 1000000 + 0.5) + (long long)floor(v[at] * 1000000 + 0.5);
    }
    printf("%lld\n", sum);
    return 0;
}
