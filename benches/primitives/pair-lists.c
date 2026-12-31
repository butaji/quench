// The map and the turn are one walk, and the pairs of two rounds lie in two blocks used by turns.
#include <stdio.h>
#include <stdlib.h>

typedef struct Pair {
  long car;
  struct Pair *cdr;
} Pair;

int main(int count, char **args) {
  static Pair one[500], two[500];
  Pair *list = 0, *old = one, *new = two;
  long sum = 0, rounds = atol(args[1]);
  for (int i = 0; i < 500; i++) old[i] = (Pair){i, list}, list = old + i;
  for (long r = 0; r < rounds; r++) {
    Pair *turned = 0;
    int i = 0;
    for (Pair *p = list; p; p = p->cdr) new[i] = (Pair){(p->car + (r & 7)) & 1023, turned}, turned = new + i++;
    list = turned;
    Pair *other = old;
    old = new, new = other;
    sum = (sum + list->car) & 0xffffff;
  }
  printf("%ld\n", sum);
}
