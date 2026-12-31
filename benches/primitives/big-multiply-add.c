// A machine word holds the whole product, so no halves are needed.
#include <stdio.h>
#include <stdlib.h>

static long multiply_add(const int *t, long x, int *w, int n) {
  long carry = 0;
  for (int i = 0; i < n; i++) {
    long l = x * t[i] + w[i] + carry;
    carry = l >> 28;
    w[i] = l & 0xfffffff;
  }
  return carry;
}

int main(int count, char **args) {
  int a[40], b[40];
  long sum = 0, rounds = atol(args[1]);
  for (long i = 0; i < 40; i++) a[i] = (i * 7654321 + 12345) & 0xfffffff, b[i] = 0;
  for (long r = 0; r < rounds; r++) sum = (sum + multiply_add(a, (r * 1234567 + 89) & 0xfffffff, b, 40)) & 0xfffffff;
  printf("%ld\n", sum);
}
