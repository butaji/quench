// OPS_PER_ITER=384000
// C analogue of p25_growing_store.js: the same 30-bit digit multiply-accumulate rows by 14-bit scalars, with digits
// in int32 arrays and products in int64 (the JS doubles stay exact below 2^53, so the carries and masks agree).
// The JS digit arrays grow by index stores; here they are fixed arrays filled in the same order.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")
#define DM 0x3fffffff
#define LIMBS 40
#define REPS 240

typedef struct { int32_t *array; } Bignum;

static int64_t NOINL am(const Bignum *self, int32_t i, int64_t x, Bignum *w, int32_t j, int64_t c, int32_t n) {
  const int32_t *a = self->array;
  int32_t *wa = w->array;
  while (--n >= 0) {
    int64_t t = (int64_t)a[i++] * x + wa[j] + c;
    c = t >> 30;
    wa[j++] = (int32_t)(t & DM);
  }
  return c;
}

static void NOINL grow_digits(int32_t *a, int32_t seed, int32_t count, int32_t mask) {
  for (int32_t i = 0; i < count; i++) {
    seed = (int32_t)((uint32_t)seed * 69069u + 1u);
    a[i] = (int32_t)(seed & mask);
  }
}

static void NOINL multiply_to(const Bignum *x, const int32_t *ys, Bignum *r) {
  int32_t *rd = r->array;
  for (int32_t k = 0; k < 2 * LIMBS; k++) rd[k] = 0;
  for (int32_t i = 0; i < LIMBS; i++) rd[i + LIMBS] = (int32_t)am(x, 0, ys[i], r, i, 0, LIMBS);
}

static int32_t run_iter(void) {
  int32_t xa[LIMBS], ya[LIMBS], ra[2 * LIMBS];
  Bignum x = {xa}, r = {ra};
  grow_digits(xa, 7, LIMBS, DM);
  ESCAPE(&x);
  ESCAPE(&r);
  uint32_t chk = 0;
  for (int32_t rep = 0; rep < REPS; rep++) {
    BODY_BARRIER();
    grow_digits(ya, 11 + rep, LIMBS, 0x3fff);
    multiply_to(&x, ya, &r);
    for (int32_t k = 0; k < 2 * LIMBS; k++) chk = chk * 31u + (uint32_t)ra[k];
  }
  return (int32_t)chk;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p25_growing_store %d\n", (int32_t)sum);
  return 0;
}
