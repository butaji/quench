// The p63 checksum: Edge 0 has direction FORWARD (1) and picks b = 2, Edge 1 has BACKWARD (2) and picks a = 3, over
// 1000000 steps per run. The direction is read from the edge's field, as the JS reads it, behind a barrier.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

typedef struct { int32_t dir, a, b; } Edge;

static int32_t NOINL pick(const Edge *e) { return e->dir == 1 ? e->b : e->a; }

static int32_t run_iter(void) {
  Edge edges[2] = {{1, 1, 2}, {2, 3, 4}};
  ESCAPE(edges);
  uint32_t acc = 0;
  for (int32_t j = 0; j < 1000000; j++) {
    BODY_BARRIER();
    acc = acc + (uint32_t)pick(&edges[j & 1]);
  }
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum = sum + (uint32_t)run_iter();
  printf("p63_once_global_const %d\n", (int32_t)sum);
  return 0;
}
