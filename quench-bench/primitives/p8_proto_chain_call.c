// OPS_PER_ITER=1024000
// C analogue of p8_proto_chain_call.js. Each class gets a vtable holding the entries it inherits (base
// is_satisfied/is_input copied in) plus its own overrides; call sites dispatch through constraint->vt.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

typedef struct { int32_t value; int32_t mark; int32_t walk_strength; } Variable;
typedef struct Constraint Constraint;
typedef struct {
  void (*choose_method)(Constraint *self, int32_t mark);
  int32_t (*is_satisfied)(const Constraint *self);
  int32_t (*is_input)(const Constraint *self);
  int32_t (*execute)(Constraint *self);
} VTable;
struct Constraint {
  const VTable *vt;
  int32_t strength;
  int32_t satisfied;
  Variable *v1; /* unary: the output variable */
  Variable *v2; /* binary: second variable */
};

/* Constraint base methods. */
static int32_t NOINL base_is_satisfied(const Constraint *self) { return self->satisfied; }
static int32_t NOINL base_is_input(const Constraint *self) { (void)self; return 0; }

/* Unary and binary overrides of chooseMethod. */
static void NOINL unary_choose(Constraint *self, int32_t mark) {
  self->satisfied = self->v1->mark != mark && self->strength < self->v1->walk_strength;
  if (self->satisfied) self->v1->mark = mark;
}
static void NOINL binary_choose(Constraint *self, int32_t mark) {
  self->satisfied = self->v1->mark == mark && self->v2->mark != mark && self->strength < self->v2->walk_strength;
  if (self->satisfied) self->v2->mark = mark;
}

/* Leaf overrides. */
static int32_t NOINL edit_is_input(const Constraint *self) { (void)self; return 1; }
static int32_t NOINL stay_execute(Constraint *self) { return self->v1->value; }
static int32_t NOINL edit_execute(Constraint *self) {
  self->v1->value = (self->v1->value + 1) & 0xffff;
  return self->v1->value;
}
static int32_t NOINL equality_execute(Constraint *self) {
  self->v2->value = self->v1->value;
  return self->v2->value;
}
static int32_t NOINL scale_execute(Constraint *self) {
  self->v2->value = (self->v1->value * 3 + 1) & 0xffff;
  return self->v2->value;
}

static const VTable VT_STAY = {unary_choose, base_is_satisfied, base_is_input, stay_execute};
static const VTable VT_EDIT = {unary_choose, base_is_satisfied, edit_is_input, edit_execute};
static const VTable VT_EQUALITY = {binary_choose, base_is_satisfied, base_is_input, equality_execute};
static const VTable VT_SCALE = {binary_choose, base_is_satisfied, base_is_input, scale_execute};

static void init_constraint(Constraint *c, const VTable *vt, int32_t strength, Variable *v1, Variable *v2) {
  c->vt = vt;
  c->strength = strength;
  c->satisfied = 0;
  c->v1 = v1;
  c->v2 = v2;
}

static int32_t run_iter(void) {
  Variable vars[16];
  for (int32_t i = 0; i < 16; i++) {
    vars[i].value = i;
    vars[i].mark = 0;
    vars[i].walk_strength = i & 7;
  }
  Constraint cs[64];
  for (int32_t k = 0; k < 64; k++) {
    switch (k & 3) {
      case 0: init_constraint(&cs[k], &VT_STAY, 2, &vars[k & 15], NULL); break;
      case 1: init_constraint(&cs[k], &VT_EDIT, 0, &vars[(k + 1) & 15], NULL); break;
      case 2: init_constraint(&cs[k], &VT_EQUALITY, 1, &vars[(k + 5) & 15], &vars[k & 15]); break;
      default: init_constraint(&cs[k], &VT_SCALE, 3, &vars[(k + 3) & 15], &vars[(k + 9) & 15]); break;
    }
  }
  ESCAPE(vars);
  ESCAPE(cs);
  uint32_t acc = 0;
  for (int32_t r = 0; r < 4000; r++) {
    for (int32_t j = 0; j < 64; j++) {
      BODY_BARRIER();
      Constraint *c = &cs[j];
      c->vt->choose_method(c, r);
      acc += (uint32_t)(c->vt->is_satisfied(c) ? 1 : 0);
      acc += (uint32_t)(c->vt->is_input(c) ? 2 : 0);
      acc += (uint32_t)c->vt->execute(c);
    }
  }
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p8_proto_chain_call %d\n", (int32_t)sum);
  return 0;
}
