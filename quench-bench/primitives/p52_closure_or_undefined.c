// OPS_PER_ITER=3000
// C analogue of p52_closure_or_undefined.js. pick() yields a closure, null, or undefined (an unassigned var); run()
// calls the closure only when the value is neither null nor undefined, then counts the strict tests against void 0 and null.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

typedef enum { K_CLOSURE, K_NULL, K_UNDEF } Kind;

static int32_t NOINL inc(int32_t x) { return x + 1; }

static Kind NOINL pick(int32_t k) {
  switch (k & 3) {
    case 1: return K_CLOSURE;
    case 2: return K_NULL;
    default: return K_UNDEF;
  }
}

static int32_t NOINL run(int32_t k) {
  Kind f = pick(k);
  int32_t acc = 0;
  if (f == K_CLOSURE) acc = inc(k);
  if (f == K_UNDEF) acc += 7;
  if (f == K_NULL) acc += 3;
  return acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++)
    for (int32_t k = 0; k < 3000; k++) {
      int32_t v = (int32_t)(i + k);
      ESCAPE(v);
      sum += (uint32_t)run(v);
    }
  printf("p52_closure_or_undefined %d\n", (int32_t)sum);
  return 0;
}
