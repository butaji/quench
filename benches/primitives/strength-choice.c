// The same ring with a strength as its integer value, so Strength.stronger and weaker become < and >.
// One step is one choose call on one of 64 constraints; 64 steps per round.
#include <stdio.h>
#include <stdlib.h>

enum { NONE = 0, FORWARD = 1, BACKWARD = 2 };

typedef struct {
  int mark;
  int walk;
} Var;

typedef struct {
  int strength;
  Var *v1, *v2;
  int direction;
} Con;

static void choose_method(Con *c, int mark) {
  if (c->v1->mark == mark)
    c->direction = (c->v2->mark != mark && c->strength < c->v2->walk) ? FORWARD : NONE;
  if (c->v2->mark == mark)
    c->direction = (c->v1->mark != mark && c->strength < c->v1->walk) ? BACKWARD : NONE;
  if (c->v1->walk > c->v2->walk)
    c->direction = c->strength < c->v1->walk ? BACKWARD : NONE;
  else
    c->direction = c->strength < c->v2->walk ? FORWARD : BACKWARD;
}

static Var vars[64];
static Con cons[64];

int main(int count, char **args) {
  long rounds = atol(args[1]);
  long total = 0;
  for (int i = 0; i < 64; i++) {
    vars[i].mark = 0;
    vars[i].walk = i % 6;
  }
  for (int j = 0; j < 64; j++) {
    cons[j].strength = (j * 5) % 6;
    cons[j].v1 = &vars[j];
    cons[j].v2 = &vars[(j + 1) % 64];
    cons[j].direction = NONE;
  }
  for (long r = 0; r < rounds; r++) {
    int mark = (int)(r + 1);
    for (int k = 0; k < 64; k++) {
      vars[k].mark = (k + r) % 3 == 0 ? mark : 0;
      vars[k].walk = (int)((k * 7 + r * 5) % 6);
    }
    for (int c = 0; c < 64; c++) {
      choose_method(&cons[c], mark);
      total += cons[c].direction;
    }
  }
  printf("%ld\n", total);
}
