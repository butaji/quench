// OPS_PER_ITER=1000000
// C analogue of p19_field_across_join.js: t->state read once, reused across the join and the store to s->current.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")

typedef struct Task { struct Task *link; int32_t id, state; } Task;
typedef struct Sched { int32_t current, held; } Sched;

static int32_t run_iter(void) {
  Task *head = NULL;
  for (int32_t k = 0; k < 1000; k++) {
    Task *t = malloc(sizeof *t);
    if (!t) abort();
    t->link = head; t->id = k; t->state = k & 7;
    head = t;
  }
  Sched *s = malloc(sizeof *s);
  if (!s) abort();
  s->current = 0; s->held = 0;
  uint32_t sum = 0;
  for (int32_t w = 0; w < 1000; w++) {
    for (Task *t = head; t != NULL; t = t->link) {
      BODY_BARRIER();
      if ((t->state & 4) != 0) s->held = s->held + 1;
      else if (t->state == 2) sum += 3;
      else { s->current = t->id; if (t->state == 3) sum += (uint32_t)t->id; }
    }
  }
  int32_t result = (int32_t)(sum + (uint32_t)s->held + (uint32_t)s->current);
  for (Task *t = head; t != NULL;) { Task *next = t->link; free(t); t = next; }
  free(s);
  return result;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t total = 0;
  for (long i = 0; i < n; i++) total += (uint32_t)run_iter();
  printf("p19_field_across_join %d\n", (int32_t)total);
  return 0;
}
