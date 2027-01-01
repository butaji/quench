// The same chain in plain arrays: one int stack serves addPropagate (constraints) and removePropagateFrom (variables).
// One step is one item popped from the stack; 30 variables and 29 constraints, so 59 steps per round.
#include <stdio.h>
#include <stdlib.h>

#define N 30

typedef struct {
  long value;
  int mark, determinedBy, walk, stay;
} Var;

static Var vars[N];
static int stack[N + 1];
static int top;

/* Constraint c joins variable c (input) to variable c+1 (output), always satisfied in the forward direction. */
static void recalculate(int c) {
  const Var *in = &vars[c];
  Var *out = &vars[c + 1];
  out->walk = 1 > in->walk ? 1 : in->walk;
  out->stay = in->stay;
  if (out->stay) out->value = in->value + 1;
}

static void remove_propagate_from(int start) {
  vars[start].determinedBy = -1;
  vars[start].walk = 6;
  vars[start].stay = 1;
  top = 0;
  stack[top++] = start;
  while (top > 0) {
    int v = stack[--top];
    /* Constraint v is the only non-determining one: v-1 determines v, and v is not the last variable. */
    if (v < N - 1 && v != vars[v].determinedBy) {
      recalculate(v);
      stack[top++] = v + 1;
    }
  }
}

static int add_propagate(int c, int mark) {
  top = 0;
  stack[top++] = c;
  while (top > 0) {
    int d = stack[--top];
    if (vars[d + 1].mark == mark) return 0;
    recalculate(d);
    if (d + 1 < N - 1) stack[top++] = d + 1;
  }
  return 1;
}

int main(int count, char **args) {
  long rounds = atol(args[1]);
  long sum = 0;
  for (int i = 0; i < N; i++) {
    vars[i].value = 0;
    vars[i].mark = 0;
    vars[i].walk = 6;
    vars[i].stay = 1;
    vars[i].determinedBy = i - 1;
  }
  for (long r = 0; r < rounds; r++) {
    int mark = (int)(r + 1);
    vars[0].value = r;
    remove_propagate_from(0);
    add_propagate(0, mark);
    sum += vars[N - 1].value;
  }
  printf("%ld\n", sum);
}
