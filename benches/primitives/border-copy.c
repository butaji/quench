// Border copy of a 32 by 32 grid with a one-cell border: edges from inside, negated for b 1 or 2, corners averaged.
// The program's b 1 branch never reaches its left and right loop, so that loop is absent here too.
#include <stdio.h>
#include <stdlib.h>

#define W 32
#define H 32
#define RS (W + 2)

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

static double x[RS * RS];

int main(int count, char **args) {
  long rounds = atol(args[1]);
  double total = 0;
  for (int k = 0; k < RS * RS; k++) x[k] = (k % 5) * 0.25;
  for (long r = 0; r < rounds; r++) {
    long cell = ((r * 7) % 32 + 1) * RS + (r * 13) % 32 + 1;
    x[cell] += 0.5 + (r % 4) * 0.25;
    set_bnd((int)(r % 3), x);
  }
  for (int k = 0; k < RS * RS; k++) total += x[k];
  printf("%.0f\n", __builtin_floor(total * 1000));
}
