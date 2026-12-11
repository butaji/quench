// OPS_PER_ITER=64
// C analogue of p57_loose_nullish_identity.js: x is null exactly when k is odd, and the field g is null when k & 4 or k is odd.
// Each nullish decision of the JS step adds its weight into r, summed into an int32 that wraps as `| 0` does, 64 steps per pass.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static int32_t step(int32_t k) {
  int x_null = (k & 1) != 0;
  int g_null = (k & 4) != 0 || x_null;
  int32_t r = 0;
  r += (x_null ? 32 : 0) + (x_null ? 0 : 64);
  if (x_null) r += 1;
  if (!x_null) r += 2;
  if (x_null) r += 4;
  if (x_null) r += 8;
  if (g_null) r += 128;
  if (g_null) r += 256;
  return r;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  int32_t sum = 0;
  for (long i = 0; i < n; i++)
    for (int32_t k = 0; k < 64; k++)
      sum = (int32_t)((uint32_t)sum + (uint32_t)step(k));
  printf("p57_loose_nullish_identity %d\n", sum);
  return 0;
}
