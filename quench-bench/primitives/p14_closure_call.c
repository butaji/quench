// OPS_PER_ITER=1000000
// C analogue of p14_closure_call.js: a closure is a code pointer plus a heap struct env holding the
// captured locals. Factories and every closure invocation are NOINL, as the JS calls are.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

struct env;
typedef struct closure { int32_t (*code)(struct env *e, int32_t x); struct env *env; } Closure;
struct env { int32_t k; int32_t count; Closure f, g; };

static int32_t NOINL adder_code(struct env *e, int32_t x) {
  return (int32_t)((uint32_t)x + (uint32_t)e->k);
}
static int32_t NOINL counter_code(struct env *e, int32_t step) {
  e->count = (int32_t)((uint32_t)e->count + (uint32_t)step);
  return e->count;
}
static int32_t NOINL compose_code(struct env *e, int32_t x) {
  return e->f.code(e->f.env, e->g.code(e->g.env, x));
}

static struct env *env_new(void) {
  struct env *e = malloc(sizeof *e);
  if (e == NULL) abort();
  return e;
}
static Closure NOINL make_adder(int32_t k) {
  struct env *e = env_new();
  e->k = k;
  return (Closure){adder_code, e};
}
static Closure NOINL make_counter(int32_t start) {
  struct env *e = env_new();
  e->count = start;
  return (Closure){counter_code, e};
}
static Closure NOINL make_compose(Closure f, Closure g) {
  struct env *e = env_new();
  e->f = f;
  e->g = g;
  return (Closure){compose_code, e};
}

static int32_t run_iter(void) {
  uint32_t acc = 0;
  for (int32_t r = 0; r < 62500; r++) {
    BODY_BARRIER();
    Closure add = make_adder(r & 15);
    Closure ctr = make_counter(r);
    Closure f = make_compose(add, ctr);
    ESCAPE(f.env);
    for (int32_t j = 0; j < 4; j++) acc += (uint32_t)f.code(f.env, j);
    acc += (uint32_t)ctr.code(ctr.env, 1);
    free(f.env);
    free(add.env);
    free(ctr.env);
  }
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p14_closure_call %d\n", (int32_t)sum);
  return 0;
}
