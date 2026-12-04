// OPS_PER_ITER=64
// C analogue of p60_arguments_kind_groups.js: each step adds 11 + 10 + 21 + 31 + 20 = 93 whatever k is (shape(k) of
// one number is 11, shape("a") of one text 10, shape(1, "a") and shape(k, 2, 3) of two and three arguments 21 and 31,
// shape(true, k) of a boolean and two arguments 20), summed into an int32 that wraps as the JS `| 0` does.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  int32_t total = 0;
  for (long i = 0; i < n; i++)
    for (int32_t k = 0; k < 64; k++)
      total = (int32_t)((uint32_t)total + 93u);
  printf("p60_arguments_kind_groups %d\n", total);
  return 0;
}
