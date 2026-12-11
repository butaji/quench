// The p70 checksum: over j < 1000000 the areas rotate 49 (square), 36 (rectangle), 15 (triangle) by j % 3, summed
// mod 2^32 per run.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))

static int32_t NOINL area_of(int32_t k) { return k == 0 ? 49 : k == 1 ? 36 : 15; }

static int32_t run_iter(void) {
  uint32_t acc = 0;
  for (int32_t j = 0; j < 1000000; j++) acc = acc + (uint32_t)area_of(j % 3);
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum = sum + (uint32_t)run_iter();
  printf("p70_poly_site %d\n", (int32_t)sum);
  return 0;
}
