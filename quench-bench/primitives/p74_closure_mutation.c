// The p74 checksum: total is the running sum of 3 * (j & 255) mod 2^32, and acc adds total after each step.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")

static int32_t run_iter(void) {
  uint32_t total = 0, acc = 0;
  for (int32_t j = 0; j < 1000000; j++) {
    BODY_BARRIER();
    total = total + 3u * (uint32_t)(j & 255);
    acc = acc + total;
  }
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum = sum + (uint32_t)run_iter();
  printf("p74_closure_mutation %d\n", (int32_t)sum);
  return 0;
}
