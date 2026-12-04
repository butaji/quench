// OPS_PER_ITER=1000000
// C analogue of p20_receiver_across_call.js: the walk keeps `s` in a callee-saved register across the
// non-inlined visit call.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")

typedef struct Node { int32_t id; struct Node *link; int32_t hits; } Node;
typedef struct Sched { Node *current; int32_t last; } Sched;

static NOINL Node *visit(Node *t, Sched *s) { (void)s; t->hits = (t->hits + 1) & 0xffff; return t->link; }

static NOINL int32_t walk(Sched *s, Node *head) {
  uint32_t sum = 0;
  for (int32_t w = 0; w < 1000; w++) {
    for (Node *t = head; t != NULL;) {
      BODY_BARRIER();
      s->current = t;
      s->last = t->id;
      sum += (uint32_t)t->id;
      t = visit(t, s);
    }
  }
  return (int32_t)sum;
}

static int32_t run_iter(void) {
  Node *head = NULL;
  for (int32_t k = 0; k < 1000; k++) {
    Node *o = malloc(sizeof *o);
    if (!o) abort();
    o->id = k; o->link = head; o->hits = 0;
    head = o;
  }
  Sched s = {NULL, 0};
  int32_t result = (int32_t)((uint32_t)walk(&s, head) + (uint32_t)s.last);
  for (Node *o = head; o != NULL;) { Node *next = o->link; free(o); o = next; }
  return result;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t total = 0;
  for (long i = 0; i < n; i++) total += (uint32_t)run_iter();
  printf("p20_receiver_across_call %d\n", (int32_t)total);
  return 0;
}
