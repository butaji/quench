// The p71 checksum: object k holds x = 3k+1 and its val returns x + k = 4k+1, so over j < 1000000 the site sums
// 4*(j % 12) + 1, mod 2^32 per run.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))

static int32_t NOINL val_of(int32_t k) { return 4 * k + 1; }

static int32_t run_iter(void) {
  uint32_t acc = 0;
  for (int32_t j = 0; j < 1000000; j++) acc = acc + (uint32_t)val_of(j % 12);
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum = sum + (uint32_t)run_iter();
  printf("p71_mega_site %d\n", (int32_t)sum);
  return 0;
}
