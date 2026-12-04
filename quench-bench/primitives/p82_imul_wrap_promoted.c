// The p82 checksum: each call runs the kernel over i in [0, 1000), acc = (acc + imul(i, i ^ 0x5bd1)) wrapped to int32,
// and the calls' results are summed with the same int32 wrap, as the JS does at each step.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static int32_t hot_kernel(void) {
  uint32_t acc = 0;
  for (int32_t i = 0; i < 1000; i++) {
    uint32_t product = (uint32_t)i * (uint32_t)(i ^ 0x5bd1);
    acc = acc + product;
  }
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long k = 0; k < n; k++) sum = sum + (uint32_t)hot_kernel();
  printf("p82_imul_wrap_promoted %d\n", (int32_t)sum);
  return 0;
}
