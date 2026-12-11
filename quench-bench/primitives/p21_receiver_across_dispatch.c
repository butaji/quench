// OPS_PER_ITER=1000000
// C analogue of p21_receiver_across_dispatch.js: the walk calls visit through a per-kind function table
// and keeps `s` in a callee-saved register across the indirect call.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")

typedef struct Node { int32_t kind; int32_t id; struct Node *link; int32_t hits; } Node;
typedef struct Sched { Node *current; int32_t last; int32_t count; double held; } Sched;
typedef Node *(*Visit)(Node *, Sched *);

static NOINL Node *visit_a(Node *t, Sched *s) { (void)s; t->hits = (t->hits + 1) & 0xffff; return t->link; }
static NOINL Node *visit_b(Node *t, Sched *s) { (void)s; t->hits = (t->hits + 2) & 0xffff; return t->link; }
static NOINL Node *visit_c(Node *t, Sched *s) { (void)s; t->hits = (t->hits + 3) & 0xffff; return t->link; }
static Visit const visits[3] = {visit_a, visit_b, visit_c};

static NOINL int32_t walk(Sched *s, Node *head) {
  uint32_t sum = 0;
  for (int32_t w = 0; w < 1000; w++) {
    for (Node *t = head; t != NULL;) {
      BODY_BARRIER();
      if (t->hits == 0xffff) {
        s->held = s->held + 1;
        t = t->link;
        continue;
      }
      s->count = (s->count + 1) & 0xfffffff;
      s->current = t;
      s->last = t->id;
      sum += (uint32_t)t->id;
      t = visits[t->kind](t, s);
    }
  }
  return (int32_t)sum;
}

static Sched sched;

static int32_t run_iter(void) {
  Node *head = NULL;
  for (int32_t k = 0; k < 1000; k++) {
    Node *o = malloc(sizeof *o);
    if (!o) abort();
    o->kind = k % 3; o->id = k; o->link = head; o->hits = 0;
    head = o;
  }
  int32_t result = (int32_t)((uint32_t)walk(&sched, head) + (uint32_t)sched.last);
  for (Node *o = head; o != NULL;) { Node *next = o->link; free(o); o = next; }
  return result;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t total = 0;
  for (long i = 0; i < n; i++) total += (uint32_t)run_iter();
  printf("p21_receiver_across_dispatch %d\n", (int32_t)total);
  return 0;
}
