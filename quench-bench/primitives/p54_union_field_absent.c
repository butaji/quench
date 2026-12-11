// OPS_PER_ITER=250
// C analogue of p54_union_field_absent.js. cells[] holds a Bare (no field: kind 0) at indices divisible by 4, a Holder
// whose field is null (kind 1), a Holder of a Left (kind 2) or of a Right (kind 3) elsewhere; probe() reads the field
// through the union: its value (the cell's index) plus k, k plus 10 for null, k plus 110 for undefined.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

typedef struct { int32_t kind; int32_t v; int32_t k; } Cell;

static int32_t NOINL probe(const Cell *c) {
  if (c->kind == 0) return c->k + 110;
  if (c->kind == 1) return c->k + 10;
  return c->k + c->v;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  Cell cells[16];
  for (int32_t x = 0; x < 16; x++) {
    if ((x & 3) == 0) cells[x] = (Cell){0, x, 2 + (x & 1)};
    else if (x & 2) cells[x] = (Cell){3, x, 1};
    else if (x & 4) cells[x] = (Cell){1, x, 1};
    else cells[x] = (Cell){2, x, 1};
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
  printf("p54_union_field_absent %d\n", (int32_t)sum);
  return 0;
}
