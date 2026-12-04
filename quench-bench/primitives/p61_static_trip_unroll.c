// The p61 checksum: build(k, ...) adds each argument's term (a number n*n, a text 4, null 5, an object its v) and counts
// its cells, and sum() returns the head plus 100 per cell. So step(k) = 4*k*k + 1341 (k*k for each number k, the cells
// 4+3+6 counted at 100), summed int32 per outer iteration as the JS `| 0` does.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static int32_t step(int32_t k) {
  int32_t sq = k * k;
  int32_t a = sq + 4 + 7 + 5 + 4 * 100;        /* build(k, "ab", {v:7}, null) */
  int32_t b = sq + 1 + 4 + 3 * 100;            /* build(k, 1, "xyz") */
  int32_t c = sq + 4 + 2 + 5 + sq + 9 + 6 * 100; /* build(k, "q", {v:2}, null, k, 3) */
  return a + b + c;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  int32_t total = 0;
  for (long i = 0; i < n; i++)
    for (int32_t k = 0; k < 64; k++)
      total = (int32_t)((uint32_t)total + (uint32_t)step(k));
  printf("p61_static_trip_unroll %d\n", total);
  return 0;
}
