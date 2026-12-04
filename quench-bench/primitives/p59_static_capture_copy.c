// OPS_PER_ITER=64
// C analogue of p59_static_capture_copy.js: wrap returns its argument as a number (a text reads as 0), so step(k) is
// a + (a + 1) + 0 + k with a = k & 7, summed into an int32 that wraps as the JS `| 0` does, 64 steps per pass.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static int32_t step(int32_t k) {
  int32_t a = k & 7;
  return a + (a + 1) + 0 + k;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  int32_t total = 0;
  for (long i = 0; i < n; i++)
    for (int32_t k = 0; k < 64; k++)
      total = (int32_t)((uint32_t)total + (uint32_t)step(k));
  printf("p59_static_capture_copy %d\n", total);
  return 0;
}
