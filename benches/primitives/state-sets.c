// Earley sets: the same lists of configurations, cells from a pool that is emptied each round. One add is one step.
#include <stdio.h>
#include <stdlib.h>

typedef struct Cell {
  long conf;
  struct Cell *cdr;
} Cell;

#define SETS 8
#define ADDS 200
static Cell cells[ADDS];
static Cell *sets[SETS];

static Cell *memq(long conf, Cell *l) {
  for (; l; l = l->cdr)
    if (l->conf == conf) return l;
  return 0;
}

int main(int count, char **args) {
  long rounds = atol(args[1]), sum = 0, hits = 0, seed = 7;
  for (long r = 0; r < rounds; r++) {
    long used = 0;
    for (int i = 0; i < SETS; i++) sets[i] = 0;
    for (int a = 0; a < ADDS; a++) {
      seed = (seed * 1103 + 12345) % 65536;
      long s = seed % 8, c = (seed >> 4) % 64;
      if (!memq(c, sets[s])) {
        cells[used] = (Cell){c, sets[s]};
        sets[s] = &cells[used++];
        sum = (sum + c) % 1000003;
      } else hits++;
    }
  }
  printf("%ld\n", (sum * 1000 + hits) % 1000003);
}
