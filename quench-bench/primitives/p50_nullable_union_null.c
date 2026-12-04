// OPS_PER_ITER=64000
// C analogue of p50_nullable_union_null.js: four constraint kinds in one tagged record (a `kind` word), a nullable
// determinedBy pointer, and known() non-inline as the JS call. One op = one known() call.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

typedef struct Var Var;
typedef struct { int32_t kind; Var *a; Var *b; } Constraint;
struct Var { int32_t value; int32_t mark; int32_t stay; Constraint *determined_by; };

static int32_t NOINL known(const Var *v, int32_t mark) {
  return v->mark == mark || v->stay || v->determined_by == NULL;
}

static int32_t run_iter(void) {
  Var vars[16];
  Constraint cs[64];
  for (int32_t i = 0; i < 16; i++) { vars[i] = (Var){i, 0, 0, NULL}; }
  for (int32_t k = 0; k < 64; k++) {
    Var *a = &vars[k & 15], *b = &vars[(k + 5) & 15];
    cs[k] = (Constraint){k & 3, a, b};
    if (k < 16) vars[k].determined_by = &cs[k];
  }
  ESCAPE(vars);
  ESCAPE(cs);
  uint32_t acc = 0;
  for (int32_t r = 0; r < 4000; r++) {
    for (int32_t j = 0; j < 16; j++) {
      BODY_BARRIER();
      acc = (acc + (uint32_t)(known(&vars[j], r & 7) ? 1 : 0)) | 0;
    }
  }
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p50_nullable_union_null %d\n", (int32_t)sum);
  return 0;
}
