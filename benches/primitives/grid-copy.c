#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { N = 128, ROW = 130, SIZE = 130 * 130 };
static void boundary(int b, double *x) {
  for (int i = 1; i <= N; i++) {
    x[i] = b == 2 ? -x[i + ROW] : x[i + ROW];
    x[i + (N + 1) * ROW] = b == 2 ? -x[i + N * ROW] : x[i + N * ROW];
  }
  if (b != 1) for (int j = 1; j <= N; j++) {
    x[j * ROW] = x[1 + j * ROW];
    x[N + 1 + j * ROW] = x[N + j * ROW];
  }
  int edge = (N + 1) * ROW;
  x[0] = 0.5 * (x[1] + x[ROW]);
  x[edge] = 0.5 * (x[1 + edge] + x[N * ROW]);
  x[N + 1] = 0.5 * (x[N] + x[N + 1 + ROW]);
  x[N + 1 + edge] = 0.5 * (x[N + edge] + x[N + 1 + N * ROW]);
}
__attribute__((noinline)) static void solve2(double * restrict x, double * restrict x0, double * restrict y, double * restrict y0) {
  for (int j = 1; j <= N; j++) {
    int p = j * ROW + 1;
    memcpy(x + p, x0 + p, N * sizeof(double));
    memcpy(y + p, y0 + p, N * sizeof(double));
  }
  boundary(1, x);
  boundary(2, y);
}
int main(int count, char **args) {
  static double x[SIZE], x0[SIZE], y[SIZE], y0[SIZE];
  long rounds = atol(args[1]);
  for (int i = 0; i < SIZE; i++) { y[i] = 0; x0[i] = (i % 17) * 0.25; y0[i] = (i % 13) * 0.5; }
  for (long r = 0; r < rounds; r++) { x0[5000] += 0.25; y0[9000] -= 0.5; solve2(x, x0, y, y0); }
  __asm__ volatile("" : : "m"(x), "m"(y));
  double checksum = 0;
  for (int i = 0; i < SIZE; i++) checksum += x[i] * (i % 7 + 1) + y[i] * (i % 11 + 1);
  printf("%.0f\n", __builtin_floor(checksum * 1e3));
}
