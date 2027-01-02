// NavierStokes, pressure taken from the speeds: three grids that share no cell.
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
enum { W = 64, RS = W + 2, N = RS * RS };
static double u[N], v[N], p[N];

static void subtract(double *restrict u, double *restrict v, const double *restrict p, double w, double h) {
  for (int j = 1; j <= W; j++)
    for (int at = j * RS + 1, end = at + W; at < end; at++) {
      u[at] -= w * (p[at + 1] - p[at - 1]);
      v[at] -= h * (p[at + RS] - p[at - RS]);
    }
}

int main(int count, char **args) {
  double sum = 0;
  long rounds = atol(args[1]);
  for (int k = 0; k < N; k++) p[k] = (k * 7 % 31 - 15) / 64.0;
  for (long r = 0; r < rounds; r++) {
    p[r * 13 % N] = (r % 17 - 8) / 32.0;
    subtract(u, v, p, 0.5, 0.25);
    sum += u[RS + 1 + r % W] + v[RS + 1 + r % W];
  }
  printf("%.0f\n", floor(sum * 1000));
}
