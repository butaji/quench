// OPS_PER_ITER=250
// C analogue of p53_union_field_nullable.js. cells[] holds a Holder (its link to a Leaf, whose value is the cell's index)
// at odd indices and a Bare (no link) at even ones; probe() reads the link through the union: the leaf's value plus k, or k.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

typedef struct { int32_t holder; int32_t leaf; int32_t k; } Cell;

static int32_t NOINL probe(const Cell *c) {
  if (c->holder) return c->leaf + c->k;
  return c->k;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  Cell cells[16];
  for (int32_t x = 0; x < 16; x++) {
    cells[x].holder = x & 1;
    cells[x].leaf = x;
    cells[x].k = (x & 1) ? 1 : 2;
  }
  ESCAPE(cells);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) {
    uint32_t acc = 0;
    for (int32_t j = 0; j < 250; j++) {
      const Cell *c = &cells[(j + i) & 15];
      ESCAPE(c);
      acc += (uint32_t)probe(c);
    }
    sum += acc;
  }
  printf("p53_union_field_nullable %d\n", (int32_t)sum);
  return 0;
}
