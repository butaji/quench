// The p67 checksum: scanOnce is one call of a single loop of n * 1000000 steps over uint32 state (Math.imul is the
// uint32 multiply, and each |0 is the same mod 2^32 as the uint32 add).
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")

static int32_t scan_once(long limit) {
  uint32_t h = 0x9e3779b9u, x = 1;
  for (long i = 0; i < limit; i++) {
    BODY_BARRIER();
    x = x * 1103515245u + 12345u;
    h = (h ^ x) + (h >> 5);
  }
  return (int32_t)h;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  printf("p67_osr_in_loop %d\n", scan_once(n * 1000000));
  return 0;
}
