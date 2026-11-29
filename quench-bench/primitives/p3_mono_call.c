// OPS_PER_ITER=1000000
// C analogue of p3_mono_call.js: five non-inlined calls per round, same queue and flag logic.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

typedef struct Packet { struct Packet *link; int32_t id; } Packet;
typedef struct { int32_t state; } Tcb;

static Packet *NOINL add_to(Packet *self, Packet *queue) {
  self->link = NULL;
  if (queue == NULL) return self;
  Packet *peek, *next = queue;
  while ((peek = next->link) != NULL) next = peek;
  next->link = self;
  return queue;
}
static int32_t NOINL is_held(Tcb *t) { return (t->state & 4) != 0; }
static int32_t NOINL is_held_or_suspended(Tcb *t) { return (t->state & 5) != 0 || t->state == 2; }

static int32_t run_iter(void) {
  Tcb tcb = {0};
  Packet ps[3] = {{NULL, 0}, {NULL, 1}, {NULL, 2}};
  ESCAPE(&tcb);
  ESCAPE(ps);
  int32_t c = 0;
  for (int32_t r = 0; r < 200000; r++) {
    BODY_BARRIER();
    tcb.state = r & 7;
    if (is_held_or_suspended(&tcb)) c = c + 1;
    if (is_held(&tcb)) c = c + 2;
    Packet *q = add_to(&ps[0], NULL);
    q = add_to(&ps[1], q);
    q = add_to(&ps[2], q);
    c = c + q->link->id;
  }
  return c;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p3_mono_call %d\n", (int32_t)sum);
  return 0;
}
