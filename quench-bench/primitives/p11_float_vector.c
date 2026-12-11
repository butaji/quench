// OPS_PER_ITER=1100000
// C analogue of p11_float_vector.js: Vector methods as NOINL functions taking and returning struct Vector by value.
// Build with -ffp-contract=off so no FMA changes the double rounding that JS performs.
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

#define RAYS 100000
#define SPHERE_R2 (1.5 * 1.5)

typedef struct { double x, y, z; } Vector;

static Vector NOINL v_add(Vector self, Vector w) { Vector r = {self.x + w.x, self.y + w.y, self.z + w.z}; return r; }
static Vector NOINL v_subtract(Vector self, Vector w) { Vector r = {self.x - w.x, self.y - w.y, self.z - w.z}; return r; }
static Vector NOINL v_multiply_scalar(Vector self, double w) { Vector r = {self.x * w, self.y * w, self.z * w}; return r; }
static double NOINL v_dot(Vector self, Vector w) { return self.x * w.x + self.y * w.y + self.z * w.z; }
static double NOINL v_magnitude(Vector self) { return sqrt((self.x * self.x) + (self.y * self.y) + (self.z * self.z)); }
static Vector NOINL v_normalize(Vector self) {
  double m = v_magnitude(self);
  Vector r = {self.x / m, self.y / m, self.z / m};
  return r;
}

static int32_t wrap32(int64_t v) { return (int32_t)(uint32_t)v; }

static int32_t run_iter(void) {
  Vector o = {0, 0, -5}, c = {0.25, -0.25, 2.0}, light = {0.4, 0.6, -0.7};
  ESCAPE(&o);
  ESCAPE(&c);
  ESCAPE(&light);
  double acc = 0;
  for (int32_t j = 0; j < RAYS; j++) {
    BODY_BARRIER();
    double ux = (double)((j & 255) - 128) / 256, uy = (double)(((j >> 8) & 255) - 128) / 256;
    Vector d = {ux, uy, 1};
    Vector dir = v_normalize(d);
    Vector dst = v_subtract(o, c);
    double b = v_dot(dst, dir);
    double cc = v_dot(dst, dst) - SPHERE_R2;
    double D = b * b - cc;
    double disc = D > 0 ? sqrt(D) : 0;
    double t = -b - disc;
    Vector p = v_add(o, v_multiply_scalar(dir, t));
    Vector nrm = v_normalize(v_subtract(p, c));
    double lam = v_dot(nrm, light);
    acc += lam > 0 ? lam : 0;
  }
  return wrap32((int64_t)(acc * 1000));
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p11_float_vector %d\n", (int32_t)sum);
  return 0;
}
