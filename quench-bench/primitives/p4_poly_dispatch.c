// OPS_PER_ITER=500000
// C analogue of p4_poly_dispatch.js. Four task classes behind a vtable; Holder.run is one non-inlined
// call that dispatches through task->vt->run, as the JS polymorphic task.run site does.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

typedef struct Task Task;
typedef struct { int32_t (*run)(Task *self, int32_t p); } VT;
struct Task { const VT *vt; int32_t v; };
typedef struct { Task *task; } Holder;

static int32_t NOINL idle_run(Task *t, int32_t p) { t->v = (t->v + p) & 0xffff; return t->v; }
static int32_t NOINL device_run(Task *t, int32_t p) { t->v = (t->v ^ p) & 0xffff; return t->v + 1; }
static int32_t NOINL worker_run(Task *t, int32_t p) { t->v = (t->v + (p & 7)) & 0xffff; return t->v >> 1; }
static int32_t NOINL handler_run(Task *t, int32_t p) { t->v = (t->v + p * 3) & 0xffff; return t->v & 0xff; }
static const VT VT_IDLE = {idle_run}, VT_DEVICE = {device_run}, VT_WORKER = {worker_run}, VT_HANDLER = {handler_run};

static int32_t NOINL holder_run(Holder *h, int32_t p) { return h->task->vt->run(h->task, p); }

static int32_t run_iter(void) {
  Task tasks[4] = {{&VT_IDLE, 1}, {&VT_DEVICE, 2}, {&VT_WORKER, 3}, {&VT_HANDLER, 4}};
  Holder hs[4] = {{&tasks[0]}, {&tasks[1]}, {&tasks[2]}, {&tasks[3]}};
  ESCAPE(tasks);
  ESCAPE(hs);
  uint32_t acc = 0;
  for (int32_t j = 0; j < 500000; j++) {
    BODY_BARRIER();
    acc = acc + (uint32_t)holder_run(&hs[j & 3], j);
  }
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p4_poly_dispatch %d\n", (int32_t)sum);
  return 0;
}
