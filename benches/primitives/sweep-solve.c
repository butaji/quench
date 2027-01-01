// Lin solve on a 32 by 32 grid with a one-cell border: 10 Gauss-style sweeps, each cell becomes x0 plus its four neighbours, then the border is set.
// One step is one cell of one sweep; the left neighbour is carried in a register along the row.
#include <stdio.h>
#include <stdlib.h>

#define W 32
#define H 32
#define RS (W + 2)
#define ITER 10

static void set_bnd(int b, double *x) {
  int i, j;
  if (b == 1) {
    for (i = 1; i <= W; i++) {
      x[i] = x[i + RS];
      x[i + (H + 1) * RS] = x[i + H * RS];
    }
  } else if (b == 2) {
    for (i = 1; i <= W; i++) {
      x[i] = -x[i + RS];
      x[i + (H + 1) * RS] = -x[i + H * RS];
    }
    for (j = 1; j <= H; j++) {
      x[j * RS] = x[1 + j * RS];
      x[(W + 1) + j * RS] = x[W + j * RS];
    }
  } else {
    for (i = 1; i <= W; i++) {
      x[i] = x[i + RS];
      x[i + (H + 1) * RS] = x[i + H * RS];
    }
    for (j = 1; j <= H; j++) {
      x[j * RS] = x[1 + j * RS];
      x[(W + 1) + j * RS] = x[W + j * RS];
    }
  }
  int maxEdge = (H + 1) * RS;
  x[0] = 0.5 * (x[1] + x[RS]);
  x[maxEdge] = 0.5 * (x[1 + maxEdge] + x[H * RS]);
  x[W + 1] = 0.5 * (x[W] + x[(W + 1) + RS]);
  x[(W + 1) + maxEdge] = 0.5 * (x[W + maxEdge] + x[(W + 1) + H * RS]);
}

static void lin_solve(int b, double *x, const double *x0, double a, double c) {
  double inv = 1 / c;
  for (int k = 0; k < ITER; k++) {
    for (int j = 1; j <= H; j++) {
      int base = j * RS;
      double left = x[base];
      for (int i = 1; i <= W; i++) {
        int cur = base + i;
        left = x[cur] = (x0[cur] + a * (left + x[cur + 1] + x[cur - RS] + x[cur + RS])) * inv;
      }
    }
    set_bnd(b, x);
  }
}

static double x[RS * RS], x0[RS * RS];

int main(int count, char **args) {
  long rounds = atol(args[1]);
  double total = 0;
  for (int k = 0; k < RS * RS; k++) x0[k] = (k % 17) * 0.25;
  for (long r = 0; r < rounds; r++) lin_solve((int)(r % 3), x, x0, 1, 4);
  for (int k = 0; k < RS * RS; k++) total += x[k];
  printf("%.0f\n", __builtin_floor(total * 1000000));
}
