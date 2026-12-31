// Search: the same list of pairs, each entry a pair with its key and its value. One link is one step.
#include <stdio.h>
#include <stdlib.h>

typedef struct Entry {
  long key, value;
} Entry;

typedef struct Pair {
  Entry *car;
  struct Pair *cdr;
} Pair;

#define N 40
static Entry entries[N];
static Pair cells[N];

static Entry *assq(long key, Pair *al) {
  for (; al; al = al->cdr)
    if (al->car->key == key) return al->car;
  return 0;
}

int main(int count, char **args) {
  long rounds = atol(args[1]), sum = 0, hits = 0;
  Pair *al = 0;
  for (long k = 0; k < N; k++) {
    entries[k] = (Entry){k, k * k % 1000};
    cells[k] = (Pair){&entries[k], al};
    al = &cells[k];
  }
  for (long r = 0; r < rounds; r++)
    for (long k = 0; k <= N; k++) {
      Entry *e = assq(k, al);
      if (e) sum = (sum + e->value) % 1000003, hits++;
    }
  printf("%ld\n", (sum * 41 + hits) % 1000003);
}
