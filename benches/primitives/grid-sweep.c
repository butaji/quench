#include <stdio.h>
#include <stdlib.h>

int main(int count, char **args) {
  static double x[130 * 130], y[130 * 130];
  double inv = 1 / 4.5, a = 1;
  long rounds = atol(args[1]);
  for (int i = 0; i < 130 * 130; i++) y[i] = (i % 17) * 0.25;
  for (long r = 0; r < rounds; r++)
    for (int j = 1; j <= 128; j++) {
      double *cell = x + j * 130, *up = cell - 130, *down = cell + 130, *start = y + j * 130, left = cell[0];
      for (int i = 1; i <= 128; i++) cell[i] = left = (start[i] + a * (left + cell[i + 1] + up[i] + down[i])) * inv;
    }
  printf("%.0f\n", __builtin_floor(x[5000] * 1e6));
}
