#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static long long work, loops, passes, marked[3];
static void mark(const char *form) {
  size_t n = strlen(form);
  if (n == 0 || form[n - 1] != '\n') return;
  printf("@%lld %lld %lld\n", work - marked[0], loops - marked[1], passes - marked[2]);
  marked[0] = work; marked[1] = loops; marked[2] = passes;
}
#define printf(form, ...) (printf(form, ##__VA_ARGS__), mark(form))
#define fmod(a, b) (work += 8, fmod(a, b))
#define floor(a) (work += 2, floor(a))
