// OPS_PER_ITER=1066400
// C analogue of p10_bignum_shift.js: same 28-bit limb shift, subtract and fold loops with int32 semantics.
// Left shifts go through uint32 so they wrap like JS <<; >> on int32 is arithmetic (gcc).
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

#define BI_DB 28
#define BI_DM ((int32_t)((1 << BI_DB) - 1))
#define BI_DV ((int32_t)(1 << BI_DB))
#define BI_T 32
#define BI_ROUNDS 8000
#define BI_CAP 64

typedef struct { int32_t array[BI_CAP]; int32_t t; int32_t s; } Big;

static int32_t shl32(int32_t a, int32_t b) { return (int32_t)((uint32_t)a << b); }
static int32_t wrap32(int64_t v) { return (int32_t)(uint32_t)v; }

static void clamp(Big *b) {
  int32_t c = b->s & BI_DM;
  while (b->t > 0 && b->array[b->t - 1] == c) --b->t;
}

static void NOINL l_shift_to(const Big *self, int32_t n, Big *r) {
  int32_t bs = n % BI_DB;
  int32_t cbs = BI_DB - bs;
  int32_t bm = (1 << cbs) - 1;
  int32_t ds = n / BI_DB;
  int32_t c = shl32(self->s, bs) & BI_DM;
  int32_t i;
  for (i = self->t - 1; i >= 0; --i) {
    r->array[i + ds + 1] = (self->array[i] >> cbs) | c;
    c = shl32(self->array[i] & bm, bs);
  }
  for (i = ds - 1; i >= 0; --i) r->array[i] = 0;
  r->array[ds] = c;
  r->t = self->t + ds + 1;
  r->s = self->s;
  clamp(r);
}

static void NOINL r_shift_to(const Big *self, int32_t n, Big *r) {
  r->s = self->s;
  int32_t ds = n / BI_DB;
  if (ds >= self->t) { r->t = 0; return; }
  int32_t bs = n % BI_DB;
  int32_t cbs = BI_DB - bs;
  int32_t bm = (1 << bs) - 1;
  r->array[0] = self->array[ds] >> bs;
  for (int32_t i = ds + 1; i < self->t; ++i) {
    r->array[i - ds - 1] |= shl32(self->array[i] & bm, cbs);
    r->array[i - ds] = self->array[i] >> bs;
  }
  if (bs > 0) r->array[self->t - ds - 1] |= shl32(self->s & bm, cbs);
  r->t = self->t - ds;
  clamp(r);
}

static void NOINL sub_to(const Big *self, const Big *a, Big *r) {
  int32_t i = 0, c = 0;
  int32_t m = a->t < self->t ? a->t : self->t;
  while (i < m) {
    c += self->array[i] - a->array[i];
    r->array[i++] = c & BI_DM;
    c >>= BI_DB;
  }
  if (a->t < self->t) {
    c -= a->s;
    while (i < self->t) {
      c += self->array[i];
      r->array[i++] = c & BI_DM;
      c >>= BI_DB;
    }
    c += self->s;
  } else {
    c += self->s;
    while (i < a->t) {
      c -= a->array[i];
      r->array[i++] = c & BI_DM;
      c >>= BI_DB;
    }
    c -= a->s;
  }
  r->s = (c < 0) ? -1 : 0;
  if (c < -1) r->array[i++] = BI_DV + c;
  else if (c > 0) r->array[i++] = c;
  r->t = i;
  clamp(r);
}

static int32_t run_iter(void) {
  Big x = {{0}, BI_T, 0};
  Big tmp = {{0}, 0, 0}, y = {{0}, 0, 0}, z = {{0}, 0, 0};
  for (int32_t i = 0; i < BI_T; i++) x.array[i] = (i * 40503 + 12345) & BI_DM;
  ESCAPE(&x);
  ESCAPE(&tmp);
  ESCAPE(&y);
  ESCAPE(&z);
  int32_t acc = 0;
  for (int32_t round = 0; round < BI_ROUNDS; round++) {
    BODY_BARRIER();
    int32_t n = (round * 7 + 3) % 200;
    int32_t m = (round * 11 + 5) % 200;
    l_shift_to(&x, n, &tmp);
    r_shift_to(&tmp, m, &y);
    sub_to(&y, &x, &z);
    for (int32_t k = 0; k < z.t; k++) acc = wrap32((int64_t)acc * 31 + z.array[k]);
  }
  return acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p10_bignum_shift %d\n", (int32_t)sum);
  return 0;
}
