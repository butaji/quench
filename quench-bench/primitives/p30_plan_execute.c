// OPS_PER_ITER=100000
// C analogue of p30_plan_execute.js. Each constraint's vtable holds its execute; input and output are the base's
// accessors, a branch on the direction, which the compiler inlines; the stay and edit constraints' execute is empty.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

enum { NONE = 0, FORWARD = 1, BACKWARD = -1 };
typedef struct { int32_t value; } Variable;
typedef struct Binary Binary;
struct Binary {
  void (*execute)(Binary *self);
  Variable *v1, *v2;
  int32_t direction, scale;
};
static inline Variable *input(Binary *c) { return c->direction == FORWARD ? c->v1 : c->v2; }
static inline Variable *output(Binary *c) { return c->direction == FORWARD ? c->v2 : c->v1; }
static void equality_execute(Binary *c) { output(c)->value = input(c)->value; }
static void scale_execute(Binary *c) { output(c)->value = input(c)->value * c->scale; }
static void unary_execute(Binary *c) { (void)c; }

static int32_t run_iter(void) {
  Binary *plan[100];
  Variable *head = malloc(sizeof(Variable)), *prev = head;
  head->value = 1;
  for (int32_t k = 0; k < 100; k++) {
    if (k == 0 || k == 50) {
      Binary *u = malloc(sizeof(Binary));
      *u = (Binary){unary_execute, prev, NULL, NONE, 0};
      plan[k] = u;
      continue;
    }
    Variable *next = malloc(sizeof(Variable));
    next->value = 0;
    Binary *c = malloc(sizeof(Binary));
    *c = (Binary){k % 10 == 9 ? scale_execute : equality_execute, prev, next, FORWARD, 1};
    plan[k] = c;
    prev = next;
  }
  ESCAPE(plan);
  uint32_t acc = 0;
  for (int32_t r = 0; r < 1000; r++) {
    head->value = r;
    for (int32_t i = 0; i < 100; i++) plan[i]->execute(plan[i]);
    acc += (uint32_t)prev->value;
  }
  for (int32_t k = 0; k < 100; k++) {
    if (plan[k]->v2) free(plan[k]->v2);
    free(plan[k]);
  }
  free(head);
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  int32_t n = atoi(argv[1]);
  uint32_t sum = 0;
  for (int32_t i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p30_plan_execute %d\n", (int32_t)sum);
  return 0;
}
