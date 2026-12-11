// OPS_PER_ITER=8000
// C analogue of p51_inherited_override.js. Each class's vtable holds the is_input it inherits (the base's, copied
// in) or its own override; the call site dispatches through object->vt.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

typedef struct Obj Obj;
typedef struct {
  int32_t (*is_input)(const Obj *self);
} VTable;
struct Obj {
  const VTable *vt;
  int32_t s;
};

static int32_t NOINL base_is_input(const Obj *self) { (void)self; return 0; }
static int32_t NOINL edit_is_input(const Obj *self) { (void)self; return 1; }

static const VTable VT_S = {base_is_input};
static const VTable VT_E = {edit_is_input};
static const VTable VT_B = {base_is_input};

static int32_t run_iter(void) {
  Obj objs[8];
  for (int32_t k = 0; k < 8; k++) {
    switch (k & 3) {
      case 0: objs[k].vt = &VT_S; break;
      case 1: objs[k].vt = &VT_E; break;
      default: objs[k].vt = &VT_B; break;
    }
    objs[k].s = k;
  }
  ESCAPE(objs);
  uint32_t acc = 0;
  for (int32_t r = 0; r < 1000; r++) {
    for (int32_t j = 0; j < 8; j++) {
      BODY_BARRIER();
      Obj *o = &objs[j];
      acc += (uint32_t)(o->vt->is_input(o) ? 2 : 0);
    }
  }
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p51_inherited_override %d\n", (int32_t)sum);
  return 0;
}
