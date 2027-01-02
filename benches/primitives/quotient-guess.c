// Crypto, quotient digits guessed with fractions: what isn't negative is rounded down by making it whole.
#include <stdio.h>
#include <stdlib.h>
#define T 40
#define DM 0xfffffff

int main(int count, char **args) {
  int r[T + 1], y0 = 0xfedcba9;
  long sum = 0, rounds = atol(args[1]);
  double yt = y0 * 16777216.0 + 0x123456, d1 = 4503599627370496.0 / yt, d2 = 16777216.0 / yt;
  for (long i = 0; i <= T; i++) r[i] = (i * 7654321 + 12345) & DM;
  for (long k = 0; k < rounds; k++) {
    r[k % T] = (k * 1234567) & DM;
    for (int i = T; i > 0; i--) sum += r[i] == y0 ? DM : (long)(r[i] * d1 + (r[i - 1] + 16) * d2);
    sum &= DM;
  }
  printf("%ld\n", sum);
}
