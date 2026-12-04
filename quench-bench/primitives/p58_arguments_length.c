// OPS_PER_ITER=64
// C analogue of p58_arguments_length.js: the lists of 0 to 3 arguments sum to 0, a, a + b and a + b + k, summed into an
// int32 that wraps as the JS `| 0` does, 64 steps per pass.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static int32_t step(int32_t k) {
  int32_t a = k & 7, b = (k >> 3) & 7;
  return 0 + a + (a + b) + (a + b + k);
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  int32_t total = 0;
  for (long i = 0; i < n; i++)
    for (int32_t k = 0; k < 64; k++)
      total = (int32_t)((uint32_t)total + (uint32_t)step(k));
  printf("p58_arguments_length %d\n", total);
  return 0;
}
