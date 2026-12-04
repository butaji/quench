// The p66 checksum: mix is a straight-line leaf over uint32 arithmetic (the JS |0 steps are the same mod 2^32), called
// 1000000 times per run with acc fed back as its second argument.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))

static int32_t NOINL mix(int32_t a, int32_t b) {
  int32_t h = a ^ (int32_t)((uint32_t)b * 31u);
  h = (int32_t)((uint32_t)h + ((uint32_t)h << 7) - ((uint32_t)h >> 3));
  return h ^ (int32_t)((uint32_t)a + (uint32_t)b);
}

static int32_t run_iter(void) {
  uint32_t acc = 0;
  for (int32_t j = 0; j < 1000000; j++) acc = acc + (uint32_t)mix(j, (int32_t)acc);
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum = sum + (uint32_t)run_iter();
  printf("p66_hot_leaf %d\n", (int32_t)sum);
  return 0;
}
