// NavierStokes, a place split into its cell and the rest: the machine makes it whole in one instruction.
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
enum { W = 128, M = 1000 };

int main(int count, char **args) {
  static double x[M];
  double sum = 0;
  long rounds = atol(args[1]);
  for (int k = 0; k < M; k++) x[k] = (k * 7 % 31) / 64.0 + (k >> 7) * 128;
  for (long r = 0; r < rounds; r++) {
    double part = 0;
    x[r % M] += 0.25;
    for (int i = 0; i < M; i++) {
      double at = i - x[i];
      at = at < 0.5 ? 0.5 : at > W + 0.5 ? W + 0.5 : at;
      int cell = (int)at;
      part += (at - cell) * (cell + 1);
    }
    sum += part;
  }
  printf("%.0f\n", floor(sum));
}
