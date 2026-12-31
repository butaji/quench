// The same ray and shapes in doubles, no vector is made. The operations are the program's, in its order.
#include <stdio.h>
#include <stdlib.h>
#include <math.h>

typedef struct {
  double x, y, z;
} Vector;

static double dot(Vector v, Vector w) { return v.x * w.x + v.y * w.y + v.z * w.z; }

static double sphere(Vector origin, Vector dir) {
  Vector c = {0, 0, -5};
  double r = 1.5;
  Vector dst = {origin.x - c.x, origin.y - c.y, origin.z - c.z};
  double B = dot(dst, dir);
  double C = dot(dst, dst) - r * r;
  double D = B * B - C;
  if (D > 0) return -B - sqrt(D);
  return 0;
}

static double plane(Vector origin, Vector dir) {
  Vector n = {0, -1, 0};
  double d = 1.5;
  double Vd = dot(n, dir);
  if (Vd == 0) return 0;
  double t = -(dot(n, origin) + d) / Vd;
  return t <= 0 ? 0 : t;
}

int main(int count, char **args) {
  long rounds = atol(args[1]);
  double sum = 0;
  for (long k = 0; k < rounds; k++) {
    Vector origin = {0, 0, 0};
    Vector dir = {(k * 37 % 101) / 50.5 - 1, (k * 53 % 103) / 51.5 - 1, -1};
    double m = sqrt(dir.x * dir.x + dir.y * dir.y + dir.z * dir.z);
    dir = (Vector){dir.x / m, dir.y / m, dir.z / m};
    sum += sphere(origin, dir);
    sum += plane(origin, dir);
  }
  printf("%.0f\n", floor(sum));
}
