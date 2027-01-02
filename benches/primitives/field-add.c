// A field of numbers gets another one times a number added.
#include <stdio.h>
#include <stdlib.h>

__attribute__((noinline)) static void add(double *x, const double *s, double dt, int n) {
  for (int i = 0; i < n; i++) x[i] += dt * s[i];
}

int main(int count, char **args) {
  enum { N = 4356 };
  static double x[N], s[N];
  double sum = 0;
  long rounds = atol(args[1]);
  for (int k = 0; k < N; k++) s[k] = (k * 7 % 31 - 15) / 64.0;
  for (long r = 0; r < rounds; r++) {
    s[r * 13 % N] = (r % 17 - 8) / 32.0;
    add(x, s, 0.125, N);
    sum += x[r % N];
  }
  printf("%ld\n", (long)__builtin_floor(sum * 1000));
}
