// Bind search: sixteen binding lists of one to four entries (symbol index, value); eight symbols searched in each per round,
// hits and misses mixed, the value of a hit read. One step is one link visited. Plain structs, lists in static arrays.
#include <stdio.h>
#include <stdlib.h>

typedef struct Bind {
  long key, value;
} Bind;

typedef struct Link {
  Bind *car;
  struct Link *cdr;
} Link;

static Bind binds[64];
static Link cells[64];
static long links;

static Bind *assq(long key, Link *al) {
  for (; al; al = al->cdr) {
    links++;
    if (al->car->key == key) return al->car;
  }
  return 0;
}

int main(int count, char **args) {
  long rounds = atol(args[1]), sum = 0, hits = 0;
  Link *lists[16];
  long c = 0;
  for (long b = 0; b < 16; b++) {
    long n = 1 + (b * 7) % 4;
    Link *al = 0;
    for (long j = n - 1; j >= 0; j--) {
      binds[c] = (Bind){(b + 3 * j) % 8, (b * 13 + j * 7 + 1) % 1000};
      cells[c] = (Link){&binds[c], al};
      al = &cells[c++];
    }
    lists[b] = al;
  }
  for (long r = 0; r < rounds; r++)
    for (long b = 0; b < 16; b++)
      for (long i = 0; i < 8; i++) {
        Bind *bound = assq((i + r) % 8, lists[b]);
        if (bound) sum = (sum + bound->value) % 1000003, hits++;
      }
  printf("%ld\n", (sum * 31 + hits * 7 + links) % 1000003);
}
