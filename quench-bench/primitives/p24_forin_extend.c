// OPS_PER_ITER=256000
// C analogue of p24_forin_extend.js: the same int vector math as direct NOINL calls on struct Vec values. The JS
// setup (extend copying the method table into a prototype) has no C counterpart: the methods are called directly.
// Components stay in [0, 0x7fff] (masked after each op) so every product fits in uint32, as in the JS.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

typedef struct { int32_t x, y, z; } Vec;

static Vec NOINL vec_add(Vec a, Vec v) {
  Vec r = {(a.x + v.x) & 0x7fff, (a.y + v.y) & 0x7fff, (a.z + v.z) & 0x7fff};
  return r;
}
static Vec NOINL vec_subtract(Vec a, Vec v) {
  Vec r = {(a.x - v.x) & 0x7fff, (a.y - v.y) & 0x7fff, (a.z - v.z) & 0x7fff};
  return r;
}
static Vec NOINL vec_multiply_scalar(Vec a, int32_t s) {
  Vec r = {(int32_t)((uint32_t)a.x * (uint32_t)s) & 0x7fff, (int32_t)((uint32_t)a.y * (uint32_t)s) & 0x7fff,
           (int32_t)((uint32_t)a.z * (uint32_t)s) & 0x7fff};
  return r;
}
static int32_t NOINL vec_dot(Vec a, Vec v) {
  return (int32_t)((uint32_t)a.x * (uint32_t)v.x + (uint32_t)a.y * (uint32_t)v.y + (uint32_t)a.z * (uint32_t)v.z);
}

static int32_t run_iter(void) {
  Vec pts[64];
  for (int32_t i = 0; i < 64; i++) {
    pts[i].x = (i * 521 + 7) & 0x7fff;
    pts[i].y = (i * 947 + 3) & 0x7fff;
    pts[i].z = (i * 1543 + 11) & 0x7fff;
  }
  ESCAPE(pts);
  uint32_t acc = 0;
  for (int32_t r = 0; r < 1000; r++) {
    BODY_BARRIER();
    int32_t k = (r & 1023) + 1;
    for (int32_t j = 0; j < 64; j++) {
      Vec a = pts[j], b = pts[(j + 1) & 63];
      Vec s = vec_subtract(vec_multiply_scalar(vec_add(a, b), k), b);
      pts[j] = s;
      acc += (uint32_t)vec_dot(s, a);
    }
  }
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p24_forin_extend %d\n", (int32_t)sum);
  return 0;
}
