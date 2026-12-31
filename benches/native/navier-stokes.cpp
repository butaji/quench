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
#include <cmath>
#include <cstdio>
#include <cstdlib>

namespace {
constexpr int width = 128;
constexpr int height = 128;
constexpr int row_size = width + 2;
constexpr int size = row_size * (height + 2);
constexpr int iterations = 20;
constexpr double dt = 0.1;

double dens[size], dens_prev[size], u_storage[size], u_prev_storage[size], v_storage[size], v_prev_storage[size];
double *u = u_storage, *u_prev = u_prev_storage, *v = v_storage, *v_prev = v_prev_storage;
int frames_till_adding_points = 0;
int frames_between_adding_points = 5;

void set_bnd(int b, double *x) {
    if (b == 1) {
        int i;
        for (i = 1; i <= width; ++i) {
            x[i] = x[i + row_size];
            x[i + (height + 1) * row_size] = x[i + height * row_size];
        }
        // Preserve V8's second-loop condition, which uses the exhausted i.
        for (int j = 1; i <= height; ++i) {
            x[j * row_size] = -x[1 + j * row_size];
            x[(width + 1) + j * row_size] = -x[width + j * row_size];
        }
    } else if (b == 2) {
        for (int i = 1; i <= width; ++i) {
            x[i] = -x[i + row_size];
            x[i + (height + 1) * row_size] = -x[i + height * row_size];
        }
        for (int j = 1; j <= height; ++j) {
            x[j * row_size] = x[1 + j * row_size];
            x[(width + 1) + j * row_size] = x[width + j * row_size];
        }
    } else {
        for (int i = 1; i <= width; ++i) {
            x[i] = x[i + row_size];
            x[i + (height + 1) * row_size] = x[i + height * row_size];
        }
        for (int j = 1; j <= height; ++j) {
            x[j * row_size] = x[1 + j * row_size];
            x[(width + 1) + j * row_size] = x[width + j * row_size];
        }
    }
    const int max_edge = (height + 1) * row_size;
    x[0] = 0.5 * (x[1] + x[row_size]);
    x[max_edge] = 0.5 * (x[1 + max_edge] + x[height * row_size]);
    x[width + 1] = 0.5 * (x[width] + x[width + 1 + row_size]);
    x[width + 1 + max_edge] = 0.5 * (x[width + max_edge] + x[width + 1 + height * row_size]);
}

void lin_solve(int b, double *x, const double *x0, double a, double c) {
    if (a == 0 && c == 1) {
        for (int j = 1; j <= height; ++j) {
            int current = j * row_size + 1;
            for (int i = 0; i < width; ++i, ++current) x[current] = x0[current];
        }
        set_bnd(b, x);
    } else {
        const double inv_c = 1 / c;
        for (int k = 0; k < iterations; ++k) {
            for (int j = 1; j <= height; ++j) {
                int last_row = (j - 1) * row_size;
                int current = j * row_size;
                int next_row = (j + 1) * row_size;
                double last_x = x[current];
                ++current;
                for (int i = 1; i <= width; ++i, ++current, ++last_row, ++next_row) {
                    last_x = x[current] = (x0[current] + a * (last_x + x[current + 1] + x[last_row + 1] + x[next_row + 1])) * inv_c;
                }
            }
            set_bnd(b, x);
        }
    }
}

void lin_solve2(double *x, const double *x0, double *y, const double *y0, double a, double c) {
    if (a == 0 && c == 1) {
        for (int j = 1; j <= height; ++j) {
            int current = j * row_size + 1;
            for (int i = 0; i < width; ++i, ++current) {
                x[current] = x0[current];
                y[current] = y0[current];
            }
        }
        set_bnd(1, x);
        set_bnd(2, y);
    } else {
        const double inv_c = 1 / c;
        for (int k = 0; k < iterations; ++k) {
            for (int j = 1; j <= height; ++j) {
                int last_row = (j - 1) * row_size;
                int current = j * row_size;
                int next_row = (j + 1) * row_size;
                double last_x = x[current];
                double last_y = y[current];
                ++current;
                for (int i = 1; i <= width; ++i, ++current, ++last_row, ++next_row) {
                    last_x = x[current] = (x0[current] + a * (last_x + x[current + 1] + x[last_row + 1] + x[next_row + 1])) * inv_c;
                    last_y = y[current] = (y0[current] + a * (last_y + y[current + 1] + y[last_row + 1] + y[next_row + 1])) * inv_c;
                }
            }
            set_bnd(1, x);
            set_bnd(2, y);
        }
    }
}

void add_fields(double *x, const double *s, double delta) {
    for (int i = 0; i < size; ++i) x[i] += delta * s[i];
}

void advect(int b, double *d, const double *d0, const double *vel_u, const double *vel_v) {
    const double wdt0 = dt * width;
    const double hdt0 = dt * height;
    const double wp5 = width + 0.5;
    const double hp5 = height + 0.5;
    for (int j = 1; j <= height; ++j) {
        int pos = j * row_size;
        for (int i = 1; i <= width; ++i) {
            const double x_raw = i - wdt0 * vel_u[++pos];
            const double y_raw = j - hdt0 * vel_v[pos];
            const double x = x_raw < 0.5 ? 0.5 : (x_raw > wp5 ? wp5 : x_raw);
            const int i0 = static_cast<int>(x);
            const int i1 = i0 + 1;
            const double y = y_raw < 0.5 ? 0.5 : (y_raw > hp5 ? hp5 : y_raw);
            const int j0 = static_cast<int>(y);
            const int j1 = j0 + 1;
            const double s1 = x - i0;
            const double s0 = 1 - s1;
            const double t1 = y - j0;
            const double t0 = 1 - t1;
            const int row1 = j0 * row_size;
            const int row2 = j1 * row_size;
            d[pos] = s0 * (t0 * d0[i0 + row1] + t1 * d0[i0 + row2]) +
                     s1 * (t0 * d0[i1 + row1] + t1 * d0[i1 + row2]);
        }
    }
    set_bnd(b, d);
}

void diffuse(int b, double *x, const double *x0) {
    lin_solve(b, x, x0, 0, 1);
}

void project(double *vel_u, double *vel_v, double *p, double *div) {
    const double h = -0.5 / std::sqrt(static_cast<double>(width * height));
    for (int j = 1; j <= height; ++j) {
        const int row = j * row_size;
        const int previous_row = (j - 1) * row_size;
        int prev_value = row - 1;
        int current = row;
        int next_value = row + 1;
        const int next_row = (j + 1) * row_size;
        for (int i = 1; i <= width; ++i) {
            ++current;
            ++next_value;
            ++prev_value;
            div[current] = h * (vel_u[next_value] - vel_u[prev_value] + vel_v[next_row + i] - vel_v[previous_row + i]);
            p[current] = 0;
        }
    }
    set_bnd(0, div);
    set_bnd(0, p);
    lin_solve(0, p, div, 1, 4);
    const double w_scale = 0.5 * width;
    const double h_scale = 0.5 * height;
    for (int j = 1; j <= height; ++j) {
        int prev_pos = j * row_size - 1;
        int current_pos = j * row_size;
        int next_pos = j * row_size + 1;
        int prev_row = (j - 1) * row_size;
        int current_row = j * row_size;
        int next_row = (j + 1) * row_size;
        for (int i = 1; i <= width; ++i) {
            ++current_pos;
            ++next_pos;
            ++prev_pos;
            ++current_row;
            ++next_row;
            ++prev_row;
            vel_u[current_pos] -= w_scale * (p[next_pos] - p[prev_pos]);
            vel_v[current_pos] -= h_scale * (p[next_row] - p[prev_row]);
        }
    }
    set_bnd(1, vel_u);
    set_bnd(2, vel_v);
}

void add_points() {
    for (int i = 1; i <= 64; ++i) {
        auto set_velocity = [](int x, int y, double xv, double yv) {
            const int at = (x + 1) + (y + 1) * row_size;
            u_prev[at] = xv;
            v_prev[at] = yv;
        };
        auto set_density = [](int x, int y, double value) {
            dens_prev[(x + 1) + (y + 1) * row_size] = value;
        };
        set_velocity(i, i, 64, 64);
        set_density(i, i, 5);
        set_velocity(i, 64 - i, -64, -64);
        set_density(i, 64 - i, 20);
        set_velocity(128 - i, 64 + i, -64, -64);
        set_density(128 - i, 64 + i, 30);
    }
}

void query_ui() {
    for (int i = 0; i < size; ++i) dens_prev[i] = u_prev[i] = v_prev[i] = 0;
    if (frames_till_adding_points == 0) {
        add_points();
        frames_till_adding_points = frames_between_adding_points;
        ++frames_between_adding_points;
    } else {
        --frames_till_adding_points;
    }
}

long long update() {
    query_ui();
    add_fields(u, u_prev, dt);
    add_fields(v, v_prev, dt);
    double *temp = u_prev; u_prev = u; u = temp;
    temp = v_prev; v_prev = v; v = temp;
    lin_solve2(u, u_prev, v, v_prev, 0, 1);
    project(u, v, u_prev, v_prev);
    temp = u_prev; u_prev = u; u = temp;
    temp = v_prev; v_prev = v; v = temp;
    advect(1, u, u_prev, u_prev, v_prev);
    advect(2, v, v_prev, u_prev, v_prev);
    project(u, v, u_prev, v_prev);

    add_fields(dens, dens_prev, dt);
    diffuse(0, dens_prev, dens);
    advect(0, dens, dens_prev, u, v);

    long long sum = 0;
    for (int y = 0; y < height; ++y)
        for (int x = 0; x < width; ++x)
            sum += static_cast<long long>(std::floor(dens[(x + 1) + (y + 1) * row_size] * 1e6 + 0.5));
    return sum;
}
}

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    const int rounds = std::atoi(argv[1]);
    if (rounds != 0 && rounds != 1) return 2;
    for (int i = 0; i < rounds; ++i) std::printf("%lld\n", update());
    if (rounds > 0) std::printf("NavierStokes %d\n", 1);
}
