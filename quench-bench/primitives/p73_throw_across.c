// The p73 checksum: each row of 64 values starting at r * 64 always holds a multiple of 13, so the row's first one is
// the thrown value and the row adds it to acc (the partial row sum is discarded). Checked per run mod 2^32.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static int32_t run_iter(void) {
  uint32_t acc = 0;
  for (int32_t r = 0; r < 20000; r++) {
    int32_t base = r * 64;
    int32_t first = base + ((13 - base % 13) % 13);
    acc = acc + (uint32_t)first;
  }
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum = sum + (uint32_t)run_iter();
  printf("p73_throw_across %d\n", (int32_t)sum);
  return 0;
}
