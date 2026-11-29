// OPS_PER_ITER=1000000
// C analogue of p5_fixed_array.js: int32 array of 4 and pointer-or-NULL array of 6.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

typedef struct { int32_t v; } Blk;

static uint32_t run_iter(void) {
  int32_t a2[4] = {0, 0, 0, 0};
  Blk pool[6];
  Blk *blocks[6];
  for (int32_t k = 0; k < 6; k++) { pool[k].v = k + 1; blocks[k] = &pool[k]; }
  ESCAPE(a2);
  ESCAPE(blocks);
  uint32_t s = 0;
  for (int32_t i = 0; i < 250000; i++) {
    BODY_BARRIER();
    int32_t x = a2[i & 3];
    a2[i & 3] = (int32_t)((uint32_t)x + (uint32_t)i);
    int32_t id = i % 6;
    Blk *b = blocks[id];
    blocks[id] = (b == NULL) ? &pool[id] : NULL;
    if (b != NULL) s = s + (uint32_t)b->v;
  }
  return s + (uint32_t)a2[0] + (uint32_t)a2[1] + (uint32_t)a2[2] + (uint32_t)a2[3] + (blocks[0] == NULL ? 1u : 0u);
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += run_iter();
  printf("p5_fixed_array %d\n", (int32_t)sum);
  return 0;
}
