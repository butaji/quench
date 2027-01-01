// Squaring of a 40-digit number with 28-bit digits: each digit row adds its square term, then the doubled row above it with carry.
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>

#define T 40
#define DV ((uint64_t)1 << 28)
#define DM (DV - 1)

static void square_to(const uint64_t *x, uint64_t *r) {
  int i;
  for (i = 0; i < 2 * T; i++) r[i] = 0;
  for (i = 0; i < T - 1; i++) {
    uint64_t v = x[i] * x[i] + r[2 * i];
    r[2 * i] = v & DM;
    uint64_t c = v >> 28, k = 2 * x[i];
    for (int j = 0; j < T - i - 1; j++) {
      v = k * x[i + 1 + j] + r[2 * i + 1 + j] + c;
      r[2 * i + 1 + j] = v & DM;
      c = v >> 28;
    }
    r[i + T] += c;
    if (r[i + T] >= DV) { r[i + T] -= DV; r[i + T + 1] = 1; }
  }
  uint64_t v = x[i] * x[i] + r[2 * i];
  r[2 * i] = v & DM;
  r[2 * T - 1] += v >> 28;
}

int main(int count, char **args) {
  uint64_t x[T], r[2 * T], sum = 0;
  long rounds = atol(args[1]);
  for (long q = 0; q < rounds; q++) {
    for (int i = 0; i < T; i++) x[i] = (i * 7654321ull + q * 1234567ull + 12345) & DM;
    square_to(x, r);
    for (int i = 0; i < 2 * T; i++) sum = (sum * 31 + r[i]) & DM;
  }
  printf("%llu\n", (unsigned long long)sum);
}
