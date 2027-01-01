// Keep pairs: each round makes 500 pairs, one in five kept in a ring of 64 lists (the oldest list freed), the rest freed at once.
// Pairs come from a free list over a static array; freeing a list pushes its cells back. One step is one pair made.
#include <stdio.h>
#include <stdlib.h>

typedef struct Pair {
  long car;
  struct Pair *cdr;
} Pair;

#define CELLS 32768
static Pair heap[CELLS];
static Pair *free_cells;

static Pair *make_pair(long car, Pair *cdr) {
  Pair *p = free_cells;
  if (!p) exit(1);
  free_cells = p->cdr;
  p->car = car, p->cdr = cdr;
  return p;
}
static void release(Pair *l) {
  while (l) {
    Pair *n = l->cdr;
    l->cdr = free_cells, free_cells = l;
    l = n;
  }
}

int main(int count, char **args) {
  long rounds = atol(args[1]), sum = 0;
  Pair *ring[64] = {0};
  for (int i = 0; i < CELLS - 1; i++) heap[i].cdr = &heap[i + 1];
  heap[CELLS - 1].cdr = 0;
  free_cells = &heap[0];
  for (long r = 0; r < rounds; r++) {
    Pair *kept = 0, *tmp = 0;
    for (long i = 0; i < 500; i++) {
      if (i % 5 == 0) kept = make_pair(r * 500 + i, kept);
      else tmp = make_pair(i, tmp);
    }
    release(tmp);
    release(ring[r & 63]);
    ring[r & 63] = kept;
    sum = (sum + kept->car) % 1000003;
  }
  for (int k = 0; k < 64; k++)
    for (Pair *l = ring[k]; l; l = l->cdr) sum = (sum + l->car) % 1000003;
  printf("%ld\n", sum);
}
