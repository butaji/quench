// NavierStokes, differences of neighbours: four grids that share no cell.
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
enum { W = 64, RS = W + 2, N = RS * RS };
static double u[N], v[N], p[N], divided[N];

static void differences(const double *restrict u, const double *restrict v, double *restrict p, double *restrict d, double h) {
  for (int j = 1; j <= W; j++)
    for (int at = j * RS + 1, end = at + W; at < end; at++) {
      d[at] = h * (u[at + 1] - u[at - 1] + v[at + RS] - v[at - RS]);
      p[at] = 0;
    }
}

int main(int count, char **args) {
  double sum = 0;
  long rounds = atol(args[1]);
  for (int k = 0; k < N; k++) u[k] = (k * 7 % 31 - 15) / 64.0, v[k] = (k * 11 % 37 - 18) / 64.0;
  for (long r = 0; r < rounds; r++) {
    u[r * 13 % N] += 0.25;
    differences(u, v, p, divided, -0.5 / W);
    sum += divided[RS + 1 + r % W] + p[RS + 1 + r % W];
  }
  printf("%.0f\n", floor(sum * 1000));
}
