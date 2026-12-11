// The p64 checksum: each run makes 1000 lists of 15 pairs, the j-th holding j..j+14, and sums their elements, so the
// list of j sums to 15*j + 105 and a run totals 7597500 (wrapped to int32 as the JS does at each step).
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static int32_t run_iter(void) {
  uint32_t acc = 0;
  for (int32_t j = 0; j < 1000; j++) {
    int32_t list_sum = 0;
    for (int32_t k = 0; k < 15; k++) list_sum += j + k;
    acc = acc + (uint32_t)list_sum;
  }
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum = sum + (uint32_t)run_iter();
  printf("p64_arguments_past_params %d\n", (int32_t)sum);
  return 0;
}
