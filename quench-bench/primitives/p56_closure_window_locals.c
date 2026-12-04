// OPS_PER_ITER=64
// C analogue of p56_closure_window_locals.js: run's value is k + 2 (+3 when k & 8) + 1000 k, summed into an int32 that
// wraps as the JS `| 0` does, 64 calls per pass.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static int32_t run(int32_t k) {
  int32_t acc = k + 2;
  if (k & 8) acc += 3;
  return acc + k * 1000;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  int32_t sum = 0;
  for (long i = 0; i < n; i++)
    for (int32_t k = 0; k < 64; k++)
      sum = (int32_t)((uint32_t)sum + (uint32_t)run(k));
  printf("p56_closure_window_locals %d\n", sum);
  return 0;
}
