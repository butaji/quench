// OPS_PER_ITER=300000
// C analogue of p6_harness_io.js: log, pow (exact squares), growable array push, and printf output.
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")

static double now_ms(void) {
  struct timespec ts;
  clock_gettime(CLOCK_REALTIME, &ts);
  return ts.tv_sec * 1e3 + ts.tv_nsec / 1e6;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  int32_t total = 0;
  double *arr = NULL;
  size_t cap = 0;
  for (long k = 0; k < n; k++) {
    double t0 = now_ms();
    size_t len = 0;
    for (int32_t i = 0; i < 100000; i++) {
      BODY_BARRIER();
      double v = floor(log((double)(i + 1))) + pow((double)(i & 255), 2);
      if (len == cap) {
        cap = cap ? cap * 2 : 1024;
        arr = realloc(arr, cap * sizeof *arr);
        if (!arr) abort();
      }
      arr[len++] = v;
    }
    int32_t s = 0;
    for (size_t j = 0; j < len; j++) s = (int32_t)((uint32_t)s + (uint32_t)(int32_t)arr[j]);
    total = (int32_t)((uint32_t)total + (uint32_t)s);
    int ok = now_ms() - t0 >= 0;
    printf("p6_harness_io iter %ld %d %s\n", k, s, ok ? "ok" : "clock");
  }
  printf("p6_harness_io %d\n", total);
  free(arr);
  return 0;
}
