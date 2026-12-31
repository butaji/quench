// Rewrite: the arguments first, then the rules of the symbol, unified one by one; the right side with the bindings is rewritten again.
// Plain structs, one bump pool that is emptied each round. Atoms are interned, so identity is equality.
#include <stdio.h>
#include <stdlib.h>

enum { PAIR = 1, SYM, ATOM };
typedef struct Obj {
  int tag;
  long key;                          /* atom: 0..9 a number, 10 'x', 11 'y', 12 'a', 13 'b'; symbol: its index */
  struct Obj *car, *cdr;             /* pair: both; symbol: car is its rule list */
} Obj;

#define RULES 100
#define POOL (1 << 20)
static Obj atoms[14], syms[8], pool[POOL];
static long used, rewrites;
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
static int one_way_unify1(Obj *term1, Obj *term2) {
  if (term2->tag != PAIR) {
    Obj *bound = assq(term2, subst);
    if (bound) return is_equal(term1, bound->cdr);
    if (term2->key < 10 && term2->tag == ATOM) return term1 == term2;
    subst = cons(cons(term2, term1), subst);
    return 1;
  }
  if (term1->tag != PAIR || term1->car != term2->car) return 0;
  Obj *l1 = term1->cdr, *l2 = term2->cdr;
  for (;;) {
    if (!l1) return !l2;
    if (!l2 || !one_way_unify1(l1->car, l2->car)) return 0;
    l1 = l1->cdr, l2 = l2->cdr;
  }
}
static Obj *apply_subst(Obj *alist, Obj *term);
static Obj *apply_subst_list(Obj *alist, Obj *l) {
  return !l ? 0 : cons(apply_subst(alist, l->car), apply_subst_list(alist, l->cdr));
}
static Obj *apply_subst(Obj *alist, Obj *term) {
  if (term->tag != PAIR) {
    Obj *bound = assq(term, alist);
    return bound ? bound->cdr : term;
  }
  return cons(term->car, apply_subst_list(alist, term->cdr));
}
static Obj *rewrite(Obj *term);
static Obj *rewrite_args(Obj *l) {
  return !l ? 0 : cons(rewrite(l->car), rewrite_args(l->cdr));
}
static Obj *rewrite(Obj *term) {
  rewrites++;
  if (term->tag != PAIR) return term;
  Obj *t = cons(term->car, rewrite_args(term->cdr));
  for (Obj *lst = term->car->car; ; lst = lst->cdr) {
    if (!lst) return t;
    subst = 0;
    if (one_way_unify1(t, lst->car->car)) return rewrite(apply_subst(subst, lst->car->cdr));
  }
}
static Obj *atom(long key) { return &atoms[key]; }
static void make_rules(void) {
  for (long r = 0; r < RULES; r++) {
    long k = 1 + r % 7, j = (r / 4) % k, shape = r % 4, c = (r / 28) % 3;
    Obj *K = &syms[k], *J = &syms[j], *lhs, *rhs;
    Obj *x = atom(10), *y = atom(11);
    if (shape == 0) {
      lhs = cons(K, cons(x, cons(y, 0)));
      rhs = cons(J, cons(y, cons(x, 0)));
    } else if (shape == 1) {
      lhs = cons(K, cons(cons(J, cons(x, 0)), cons(y, 0)));
      rhs = cons(J, cons(x, cons(y, 0)));
    } else if (shape == 2) {
      lhs = cons(K, cons(x, cons(atom(c), 0)));
      rhs = cons(J, cons(x, cons(x, 0)));
    } else {
      lhs = cons(K, cons(cons(J, cons(x, 0)), cons(cons(J, cons(y, 0)), 0)));
      rhs = cons(J, cons(y, cons(x, 0)));
    }
    K->car = cons(cons(lhs, rhs), K->car);
  }
}
static long seed = 7;
static long next(void) {
  seed = (seed * 1103 + 12345) % 65536;
  return seed;
}
static Obj *build(int depth) {
  long r = next();
  if (depth == 0 || r % 3 == 0) {
    long leaf[5] = {0, 1, 2, 12, 13};
    return atom(leaf[r % 5]);
  }
  Obj *s = &syms[1 + next() % 7];
  Obj *a = build(depth - 1), *b = build(depth - 1);
  return cons(s, cons(a, cons(b, 0)));
}

int main(int count, char **args) {
  long rounds = atol(args[1]), sum = 0;
  for (int i = 0; i < 14; i++) atoms[i].tag = ATOM, atoms[i].key = i;
  for (int i = 0; i < 8; i++) syms[i].tag = SYM, syms[i].key = i, syms[i].car = 0;
  make_rules();
  Obj *term = build(6);
  long base = used;
  for (long i = 0; i < rounds; i++) {
    used = base, rewrites = 0;
    rewrite(term);
    sum = (sum + rewrites) % 1000003;
  }
  printf("%ld\n", sum);
}
