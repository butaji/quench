// The p72 checksum: each step adds j, and adds the evicted pair's second word (j - 64) ^ 5 once the slot was filled.
// The C twin models the same churn with malloc and free of one record per step, in a ring of 64.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct { int32_t v; int32_t w; } Rec;

static int32_t run_iter(void) {
  Rec *ring[64] = {0};
  uint32_t acc = 0;
  for (int32_t j = 0; j < 1000000; j++) {
    int slot = j & 63;
    Rec *old = ring[slot];
    if (old) { acc = acc + (uint32_t)old->w; free(old); }
    Rec *r = malloc(sizeof *r);
    r->v = j; r->w = j ^ 5;
    ring[slot] = r;
    acc = acc + (uint32_t)ring[slot]->v;
  }
  for (int s = 0; s < 64; s++) free(ring[s]);
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum = sum + (uint32_t)run_iter();
  printf("p72_alloc_gc_loop %d\n", (int32_t)sum);
  return 0;
}
