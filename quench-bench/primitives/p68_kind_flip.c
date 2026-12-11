// The p68 checksum: the int phase adds 3j+1 for j < 500000, the double phase adds 3j+2.5, and the sum is exact in double
// (multiples of 0.5 below 2^53), so the final ToInt32 is the same as the integer total mod 2^32.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))

static double NOINL weight(double v, double k) { return v * k + 1; }

static int32_t run_iter(void) {
  double acc = 0;
  for (int32_t j = 0; j < 500000; j++) acc = acc + weight((double)j, 3);
  for (int32_t j = 0; j < 500000; j++) acc = acc + weight((double)j + 0.5, 3);
  return (int32_t)(int64_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum = sum + (uint32_t)run_iter();
  printf("p68_kind_flip %d\n", (int32_t)sum);
  return 0;
}
