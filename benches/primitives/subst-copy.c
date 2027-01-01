// Subst copy: apply_subst over a term of pairs with variables and numbers at the leaves, three bindings put in, a new term each round.
// Plain structs and one bump pool, emptied each round back to the term. Atoms are interned, so identity is equality.
#include <stdio.h>
#include <stdlib.h>

enum { PAIR = 1, NUM, VAR, ATOM };
typedef struct Obj {
  int tag;
  long key;
  struct Obj *car, *cdr;
} Obj;

#define POOL (1 << 20)
static Obj pool[POOL], nums[17], vars[4], atom_a, syms[3];
static Obj *LEAF[7];
static long used, visits, made, subs, seed = 5;

static Obj *cons(Obj *a, Obj *d) {
  Obj *p = &pool[used++];
  p->tag = PAIR, p->car = a, p->cdr = d;
  return p;
}
static Obj *apply_subst(Obj *alist, Obj *term);
static Obj *apply_list(Obj *alist, Obj *l) {
  if (!l) return 0;
  made++;
  Obj *head = apply_subst(alist, l->car);
  Obj *tail = apply_list(alist, l->cdr);
  return cons(head, tail);
}
static Obj *apply_subst(Obj *alist, Obj *term) {
  visits++;
  if (term->tag != PAIR) {
    for (Obj *al = alist; al; al = al->cdr)
      if (al->car->car == term) return subs++, al->car->cdr;
    return term;
  }
  made++;
  Obj *rest = apply_list(alist, term->cdr);
  return cons(term->car, rest);
}
static long next(void) {
  seed = (seed * 1103 + 12345) % 65536;
  return seed;
}
static Obj *build(int depth) {
  long r = next() >> 4;
  if (depth == 0 || (depth < 8 && r % 4 == 0)) return LEAF[r % 7];
  Obj *a = build(depth - 1);
  Obj *b = build(depth - 1);
  return cons(&syms[r % 3], cons(a, cons(b, 0)));
}

int main(int count, char **args) {
  long rounds = atol(args[1]), sum = 0;
  for (int i = 0; i < 17; i++) nums[i].tag = NUM, nums[i].key = i;
  for (int i = 0; i < 4; i++) vars[i].tag = VAR, vars[i].key = i;
  atom_a.tag = ATOM, atom_a.key = 0;
  for (int i = 0; i < 3; i++) syms[i].tag = ATOM, syms[i].key = i;
  LEAF[0] = &vars[0], LEAF[1] = &vars[1], LEAF[2] = &vars[2], LEAF[3] = &vars[3];
  LEAF[4] = &nums[4], LEAF[5] = &nums[7], LEAF[6] = &atom_a;
  Obj *term = build(8);
  long base = used;
  for (long r = 0; r < rounds; r++) {
    used = base;
    Obj *alist = cons(cons(&vars[0], &nums[r % 17]),
                      cons(cons(&vars[1], &atom_a), cons(cons(&vars[2], &nums[9]), 0)));
    visits = 0, made = 0, subs = 0;
    apply_subst(alist, term);
    sum = (sum + visits * 3 + made + subs * 5) % 1000003;
  }
  printf("%ld\n", sum);
}
