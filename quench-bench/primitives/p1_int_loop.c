// OPS_PER_ITER=1000000
// C analogue of p1_int_loop.js. uint32_t carries the same bit patterns as JS int32 with |0.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")

static int32_t run_iter(void) {
  uint32_t a = 0x9e37u, c = 0;
  for (int32_t i = 0; i < 1000000; i++) {
    BODY_BARRIER();
    a = (a << 5) ^ (a >> 3) ^ (uint32_t)i;
    if ((a & 0x100u) != 0) c = c + 1u;
    else c = c ^ (uint32_t)i;
  }
  return (int32_t)(a + c);
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p1_int_loop %d\n", (int32_t)sum);
  return 0;
}
