// Unify walk: the one_way_unify1 of the unifier on a pattern and a ground term of equal shape; the leaves bind or compare.
// Plain structs and one bump pool, emptied each unify. Atoms are interned, so identity is equality.
#include <stdio.h>
#include <stdlib.h>

enum { PAIR = 1, NUM, VAR, SYM };
typedef struct Obj {
  int tag;
  long key;
  struct Obj *car, *cdr;
} Obj;

#define POOL (1 << 18)
static Obj pool[POOL], nums[11], vars[8], syms[3];
static long used, calls, pos;
static Obj *subst;

static Obj *cons(Obj *a, Obj *d) {
  Obj *p = &pool[used++];
  p->tag = PAIR, p->car = a, p->cdr = d;
  return p;
}
static Obj *assq(Obj *key, Obj *al) {
  for (; al; al = al->cdr)
    if (al->car->car == key) return al->car;
  return 0;
}
static int is_equal(Obj *x, Obj *y) {
  if (x->tag != PAIR) return x == y;
  if (y->tag != PAIR || x->car != y->car) return 0;
  Obj *a = x->cdr, *b = y->cdr;
  for (;;) {
    if (!a) return !b;
    if (!b || !is_equal(a->car, b->car)) return 0;
    a = a->cdr, b = b->cdr;
  }
}
static int unify(Obj *t1, Obj *t2) {
  calls++;
  if (t2->tag != PAIR) {
    Obj *bound = assq(t2, subst);
    if (bound) return is_equal(t1, bound->cdr);
    if (t2->tag == NUM) return t1 == t2;
    subst = cons(cons(t2, t1), subst);
    return 1;
  }
  if (t1->tag != PAIR || t1->car != t2->car) return 0;
  Obj *l1 = t1->cdr, *l2 = t2->cdr;
  for (;;) {
    if (!l1) return !l2;
    if (!l2 || !unify(l1->car, l2->car)) return 0;
    l1 = l1->cdr, l2 = l2->cdr;
  }
}
/* mode 0: pattern; 1: matching ground term; 2: ground term with one constant from leaf 1000 on changed */
static Obj *build(int depth, int mode) {
  long p = pos++;
  if (depth == 0) {
    if (p % 3 == 0) {
      long c = (p * 7) % 10;
      if (mode == 2 && p >= 1000) c += 1;
      return &nums[c];
    }
    return mode == 0 ? &vars[(p * 5) % 8] : &nums[(p * 5) % 8];
  }
  Obj *sym = &syms[depth % 3];
  Obj *a = build(depth - 1, mode);
  Obj *b = build(depth - 1, mode);
  return cons(sym, cons(a, cons(b, 0)));
}

int main(int count, char **args) {
  long rounds = atol(args[1]), sum = 0, hits = 0, binds = 0;
  for (int i = 0; i < 11; i++) nums[i].tag = NUM, nums[i].key = i;
  for (int i = 0; i < 8; i++) vars[i].tag = VAR, vars[i].key = i;
  for (int i = 0; i < 3; i++) syms[i].tag = SYM, syms[i].key = i;
  pos = 0;
  Obj *pat = build(10, 0);
  pos = 0;
  Obj *gnd = build(10, 1);
  pos = 0;
  Obj *miss = build(10, 2);
  long base = used;
  for (long r = 0; r < rounds; r++) {
    used = base, subst = 0, calls = 0;
    if (unify(gnd, pat)) hits++;
    for (Obj *s = subst; s; s = s->cdr) binds++;
    sum = (sum + calls) % 1000003;
    used = base, subst = 0, calls = 0;
    if (unify(miss, pat)) hits++;
    sum = (sum + calls) % 1000003;
  }
  printf("%ld\n", (sum * 3 + hits * 5 + binds) % 1000003);
}
