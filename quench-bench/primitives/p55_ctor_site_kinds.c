// OPS_PER_ITER=4800
// C analogue of p55_ctor_site_kinds.js: each build links 48 cells (the list's cells, NOINL and escaped so the list is
// built each time), count walks them, and the checksum folds the counts as the JS does (int32 wrap).
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

struct cell { struct cell *cdr; };

static struct cell *NOINL build(struct cell *cells) {
  struct cell *l = NULL;
  for (int32_t k = 0; k < 48; k++) {
    struct cell *c = &cells[k];
    c->cdr = l;
    l = c;
  }
  return l;
}
static int32_t NOINL count(const struct cell *l) {
  int32_t n = 0;
  for (; l != NULL; l = l->cdr) n++;
  return n;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  static struct cell cells[48];
  ESCAPE(cells);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) {
    uint32_t acc = 0;
    for (int32_t r = 0; r < 100; r++) {
      struct cell *l = build(cells);
      ESCAPE(l);
      acc = acc * 31u + (uint32_t)count(l);
    }
    sum += acc;
  }
  printf("p55_ctor_site_kinds %d\n", (int32_t)sum);
  return 0;
}
