// OPS_PER_ITER=983040
// C analogue of p18_f64_stencil.js: the same Gauss-Seidel lin_solve sweep over double arrays, same operation order, same (sum*1000) truncation.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

enum { WIDTH = 64, HEIGHT = 64, ROW = WIDTH + 2, SIZE = ROW * (HEIGHT + 2), SWEEPS = 240 };

static int32_t run_iter(void) {
  double x[SIZE], x0[SIZE];
  for (int32_t i = 0; i < SIZE; i++) {
    x[i] = 0.0;
    x0[i] = (double)((i * 37) % 101) / 101.0;
  }
  ESCAPE(x);
  ESCAPE(x0);
  const double a = 0.2, c = 1.8;
  for (int32_t k = 0; k < SWEEPS; k++) {
    BODY_BARRIER();
    for (int32_t j = 1; j <= HEIGHT; j++) {
      int32_t row = j * ROW;
      for (int32_t t = 1; t <= WIDTH; t++) {
        int32_t p = row + t;
        x[p] = (x0[p] + a * (x[p - 1] + x[p + 1] + x[p - ROW] + x[p + ROW])) / c;
      }
    }
  }
  double sum = 0;
  for (int32_t i = 0; i < SIZE; i++) sum += x[i];
  return (int32_t)(sum * 1000.0);
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p18_f64_stencil %d\n", (int32_t)sum);
  return 0;
}
