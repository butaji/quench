// Three fields of numbers become 0, which comes as a parameter: so these are stores, no call of memset.
#include <stdio.h>
#include <stdlib.h>

__attribute__((noinline)) static void clear(double *restrict d, double *restrict u, double *restrict v, double to, int n) {
  for (int i = 0; i < n; i++) u[i] = v[i] = d[i] = to;
}

int main(int count, char **args) {
  enum { N = 4356 };
  static double d[N], u[N], v[N];
  volatile double zero = 0;
  long rounds = atol(args[1]), sum = 0;
  for (long r = 0; r < rounds; r++) {
    u[r % N] = v[r * 7 % N] = d[r * 13 % N] = 1.5;
    clear(d, u, v, zero, N);
    sum += r % 5 + u[r % N] + v[r * 7 % N] + d[r * 13 % N];
  }
  printf("%ld\n", sum);
}
