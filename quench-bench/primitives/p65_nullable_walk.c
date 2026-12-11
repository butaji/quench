// The p65 checksum: each run walks a 128-cell null-terminated list 4000 times, every walk summing 128, so a run
// totals 512000 (int32 as the JS keeps it). The walk is recursive and NOINL, as the JS recursion is native.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")

struct cell { int32_t car; struct cell *cdr; };

static struct cell cells[128];

static struct cell *NOINL build(int32_t n) {
  struct cell *l = NULL;
  for (int32_t i = 0; i < n; i++) { cells[i].car = i; cells[i].cdr = l; l = &cells[i]; }
  return l;
}
static int32_t NOINL length_rec(const struct cell *l) {
  return l == NULL ? 0 : 1 + length_rec(l->cdr);
}
static int32_t run_iter(void) {
  int32_t s = 0;
  struct cell *l = build(128);
  for (int32_t r = 0; r < 4000; r++) {
    BODY_BARRIER();
    s = (int32_t)((uint32_t)s + (uint32_t)length_rec(l));
  }
  return s;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum = sum + (uint32_t)run_iter();
  printf("p65_nullable_walk %d\n", (int32_t)sum);
  return 0;
}
