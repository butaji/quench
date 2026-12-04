// The p62 checksum: the same four method bodies as p62_union_table_throw_arm.js, called through a vtable indexed by
// j & 3 over 1000000 steps per run. Z has no method and is never reached, so its slot is absent.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

typedef struct Obj Obj;
typedef struct { int32_t (*f)(Obj *self, int32_t p); } VT;
struct Obj { const VT *vt; int32_t v; };

static int32_t NOINL a_f(Obj *o, int32_t p) { o->v = (o->v + p) & 0xffff; return o->v; }
static int32_t NOINL b_f(Obj *o, int32_t p) { o->v = (o->v ^ p) & 0xffff; return o->v + 1; }
static int32_t NOINL c_f(Obj *o, int32_t p) { o->v = (o->v + (p & 7)) & 0xffff; return o->v >> 1; }
static int32_t NOINL d_f(Obj *o, int32_t p) { o->v = (o->v + p * 3) & 0xffff; return o->v & 0xff; }
static const VT VT_A = {a_f}, VT_B = {b_f}, VT_C = {c_f}, VT_D = {d_f};

static int32_t NOINL call_f(Obj *o, int32_t p) { return o->vt->f(o, p); }

static int32_t run_iter(void) {
  Obj items[4] = {{&VT_A, 1}, {&VT_B, 2}, {&VT_C, 3}, {&VT_D, 4}};
  ESCAPE(items);
  uint32_t acc = 0;
  for (int32_t j = 0; j < 1000000; j++) {
    BODY_BARRIER();
    acc = acc + (uint32_t)call_f(&items[j & 3], j);
  }
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum = sum + (uint32_t)run_iter();
  printf("p62_union_table_throw_arm %d\n", (int32_t)sum);
  return 0;
}
