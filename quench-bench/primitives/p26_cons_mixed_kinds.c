// OPS_PER_ITER=196608
// C analogue of p26_cons_mixed_kinds.js: malloc'd cons cells whose car is tagged (0 = small int, 1 = string index
// into the same fixed table, 2 = nested pair cell), the same recursive walk dispatching on the tag, and the same
// checksum. Every cell a runIter allocates is freed before it returns. One op = one cons cell visited by the walk.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

static const char *NOINL str_of(int32_t i) {
  static const char *const table[8] = {"alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta"};
  return table[i & 7];
}

/* A cons cell: its car is (kind, num, sub), its cdr is cdr. kind 0: small int num; 1: str_of(num); 2: nested pair sub. */
typedef struct Cell { int32_t kind, num; struct Cell *sub; struct Cell *cdr; } Cell;

static Cell *NOINL sc_cons(int32_t kind, int32_t num, Cell *sub, Cell *cdr) {
  Cell *c = malloc(sizeof *c);
  if (c == NULL) abort();
  c->kind = kind;
  c->num = num;
  c->sub = sub;
  c->cdr = cdr;
  return c;
}

/* Builds an n-cell list from seed, the same stream as the JS sc_buildMixed. */
static Cell *NOINL sc_build_mixed(int32_t n, int32_t seed) {
  Cell *res = NULL;
  for (int32_t i = 0; i < n; i++) {
    seed = (int32_t)((uint32_t)seed * 69069u + 1u);
    int32_t k = seed & 3;
    if (k == 0) res = sc_cons(0, seed & 1023, NULL, res);
    else if (k == 1) res = sc_cons(1, seed & 7, NULL, res);
    else res = sc_cons(2, 0, sc_cons(0, seed & 7, NULL, NULL), res);
  }
  return res;
}

static uint32_t NOINL sc_walk(const Cell *l, uint32_t h) {
  if (l == NULL) return h;
  uint32_t v;
  if (l->kind == 0) {
    v = (uint32_t)l->num;
  } else if (l->kind == 1) {
    const char *s = str_of(l->num);
    v = (uint32_t)strlen(s) * 7u + (uint32_t)(unsigned char)s[0];
  } else {
    v = (uint32_t)l->sub->num * 5u + 3u;
  }
  return sc_walk(l->cdr, h * 31u + v);
}

static void free_list(Cell *l) {
  while (l != NULL) {
    Cell *n = l->cdr;
    if (l->kind == 2) free(l->sub);
    free(l);
    l = n;
  }
}

static int32_t run_iter(void) {
  uint32_t acc = 0;
  for (int32_t r = 0; r < 768; r++) {
    BODY_BARRIER();
    Cell *l = sc_build_mixed(256, r * 7 + 1);
    ESCAPE(l);
    acc += sc_walk(l, (uint32_t)r);
    free_list(l);
  }
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p26_cons_mixed_kinds %d\n", (int32_t)sum);
  return 0;
}
