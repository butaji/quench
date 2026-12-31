// Crypto's digit shifts: a long number of 28-bit digits, moved by whole digits and by bits, the same three steps as BigInteger.
#include <stdio.h>
#include <stdlib.h>
#define DB 28
#define DM 0xfffffff

struct num { int array[64]; int t, s; };

static void clamp(struct num *r) {
  int c = r->s & DM;
  while (r->t > 0 && r->array[r->t - 1] == c) --r->t;
}
static void dl_shift_to(const struct num *self, int n, struct num *r) {
  int i;
  for (i = self->t - 1; i >= 0; --i) r->array[i + n] = self->array[i];
  for (i = n - 1; i >= 0; --i) r->array[i] = 0;
  r->t = self->t + n;
  r->s = self->s;
}
static void l_shift_to(const struct num *self, int n, struct num *r) {
  int bs = n % DB, cbs = DB - bs, bm = (1 << cbs) - 1;
  int ds = n / DB, c = (self->s << bs) & DM, i;
  for (i = self->t - 1; i >= 0; --i) {
    r->array[i + ds + 1] = (self->array[i] >> cbs) | c;
    c = (self->array[i] & bm) << bs;
  }
  for (i = ds - 1; i >= 0; --i) r->array[i] = 0;
  r->array[ds] = c;
  r->t = self->t + ds + 1;
  r->s = self->s;
  clamp(r);
}
static void r_shift_to(const struct num *self, int n, struct num *r) {
  int ds = n / DB, bs, cbs, bm, i;
  r->s = self->s;
  if (ds >= self->t) { r->t = 0; return; }
  bs = n % DB; cbs = DB - bs; bm = (1 << bs) - 1;
  r->array[0] = self->array[ds] >> bs;
  for (i = ds + 1; i < self->t; ++i) {
    r->array[i - ds - 1] |= (self->array[i] & bm) << cbs;
    r->array[i - ds] = self->array[i] >> bs;
  }
  if (bs > 0) r->array[self->t - ds - 1] |= (self->s & bm) << cbs;
  r->t = self->t - ds;
  clamp(r);
}

int main(int count, char **args) {
  struct num a, b, c, d;
  long sum = 0, rounds = atol(args[1]), r;
  int i;
  a.t = 40; a.s = 0; b.t = c.t = d.t = 0; b.s = c.s = d.s = 0;
  for (i = 0; i < 40; i++) a.array[i] = (i * 7654321 + 12345) & DM;
  for (r = 0; r < rounds; r++) {
    dl_shift_to(&a, 1, &b);
    l_shift_to(&b, (int)((r * 7) % 61), &c);
    r_shift_to(&c, (int)((r * 11) % 61), &d);
    for (i = 0; i < d.t; i++) sum = (sum + d.array[i]) & DM;
  }
  printf("%ld\n", sum);
}
