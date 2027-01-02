// Crypto, long subtraction: digits of 28 bits, the borrow is the sign of the sum.
#include <stdio.h>
#include <stdlib.h>
#define T 40
#define DM 0xfffffff

static int sub_to(const int *restrict x, const int *restrict y, int *restrict r) {
  int c = 0;
  for (int i = 0; i < T; i++) {
    c += x[i] - y[i];
    r[i] = c & DM;
    c >>= 28;
  }
  return c;
}

int main(int count, char **args) {
  int x[T], y[T], r[T];
  long sum = 0, rounds = atol(args[1]);
  for (long i = 0; i < T; i++) x[i] = (i * 7654321 + 12345) & DM, y[i] = (i * 1234567 + 89) & DM;
  for (long k = 0; k < rounds; k++) {
    y[k % T] = (k * 7654321) & DM;
    sum = (sum + sub_to(x, y, r) + r[k * 7 % T]) & DM;
  }
  printf("%ld\n", sum);
}
