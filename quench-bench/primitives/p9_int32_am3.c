// OPS_PER_ITER=960000
// C analogue of p9_int32_am3.js: crypto's am3 over int32 limb arrays, 40x40-limb product repeated 600 times.
// All intermediates stay below 2^31 (limbs < 2^28), so int32 arithmetic matches JS exactly; the checksum is
// computed in uint32 (equal to JS's `| 0` wrap).
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")
#define DBITS 28
#define BI_DM ((1 << DBITS) - 1)
#define LIMBS 40
#define REPS 600

typedef struct { int32_t *array; } Bignum;

static int32_t NOINL am3(const Bignum *self, int32_t i, int32_t x, Bignum *w, int32_t j, int32_t c, int32_t n) {
  const int32_t *this_array = self->array;
  int32_t *w_array = w->array;
  int32_t xl = x & 0x3fff, xh = x >> 14;
  while (--n >= 0) {
    int32_t l = this_array[i] & 0x3fff;
    int32_t h = this_array[i++] >> 14;
    int32_t m = xh * l + h * xl;
    l = xl * l + ((m & 0x3fff) << 14) + w_array[j] + c;
    c = (l >> 28) + (m >> 14) + xh * h;
    w_array[j++] = l & 0xfffffff;
  }
  return c;
}

static void NOINL limbs(int32_t *a, uint64_t seed) {
  for (int32_t i = 0; i < LIMBS; i++) {
    seed = (seed * 16807u) % 2147483647u;
    a[i] = (int32_t)(seed & BI_DM);
  }
}

static void NOINL multiply_to(const Bignum *a, const Bignum *b, Bignum *r) {
  int32_t *r_array = r->array;
  for (int32_t k = 0; k < 2 * LIMBS; k++) r_array[k] = 0;
  for (int32_t i = 0; i < LIMBS; i++) r_array[i + LIMBS] = am3(a, 0, b->array[i], r, i, 0, LIMBS);
}

static int32_t run_iter(void) {
  int32_t xa[LIMBS], ya[LIMBS], ra[2 * LIMBS];
  Bignum x = {xa}, y = {ya}, r = {ra};
  limbs(xa, 7);
  limbs(ya, 11);
  ESCAPE(&x);
  ESCAPE(&y);
  ESCAPE(&r);
  uint32_t chk = 0;
  for (int32_t rep = 0; rep < REPS; rep++) {
    BODY_BARRIER();
    ya[0] = (ya[0] + rep) & BI_DM;
    multiply_to(&x, &y, &r);
    for (int32_t k = 0; k < 2 * LIMBS; k++) chk = chk * 31u + (uint32_t)ra[k];
  }
  return (int32_t)chk;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p9_int32_am3 %d\n", (int32_t)sum);
  return 0;
}
