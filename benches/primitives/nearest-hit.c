// The same scene as plain values: one ray, five shapes, an info struct returned by value and the nearest hit kept.
// One step is one shape test and its comparison; five steps per round.
#include <stdio.h>
#include <stdlib.h>
#include <math.h>

typedef struct {
  double x, y, z;
} Vector;

typedef struct {
  int kind;   /* 0 sphere: c is the center, r the radius; 1 plane: c is the normal, r is d */
  Vector c;
  double r;
} Shape;

typedef struct {
  int isHit;
  double distance;
  int shape;
} Info;

static double dot(Vector v, Vector w) { return v.x * w.x + v.y * w.y + v.z * w.z; }

static Info intersect(const Shape *s, Vector origin, Vector dir) {
  Info info = {0, 0.0, -1};
  if (s->kind == 0) {
    Vector dst = {origin.x - s->c.x, origin.y - s->c.y, origin.z - s->c.z};
    double B = dot(dst, dir);
    double C = dot(dst, dst) - s->r * s->r;
    double D = B * B - C;
    if (D > 0) {
      info.isHit = 1;
      info.distance = -B - sqrt(D);
    }
  } else {
    double Vd = dot(s->c, dir);
    if (Vd != 0) {
      double t = -(dot(s->c, origin) + s->r) / Vd;
      if (t > 0) {
        info.isHit = 1;
        info.distance = t;
      }
    }
  }
  return info;
}

int main(int count, char **args) {
  long rounds = atol(args[1]);
  Shape shapes[5] = {
    {0, {0, 0, -5}, 1.5},
    {0, {2, 0.5, -6}, 1},
    {0, {-2, -0.5, -4}, 0.75},
    {0, {0.5, 1.5, -9}, 2},
    {1, {0, -1, 0}, 1.5}
  };
  Vector origin = {0, 0, 0};
  double sum = 0;
  long hits = 0;
  for (long k = 0; k < rounds; k++) {
    Vector dir = {(k * 37 % 101) / 50.5 - 1, (k * 53 % 103) / 51.5 - 1, -1};
    double m = sqrt(dir.x * dir.x + dir.y * dir.y + dir.z * dir.z);
    dir = (Vector){dir.x / m, dir.y / m, dir.z / m};
    Info best = {0, 2000.0, -1};
    for (int i = 0; i < 5; i++) {
      Info info = intersect(&shapes[i], origin, dir);
      if (info.isHit && info.distance >= 0 && info.distance < best.distance) {
        best = info;
        best.shape = i;
        hits++;
      }
    }
    if (best.shape >= 0) sum += best.distance;
  }
  printf("%ld\n", (long)floor(sum * 1000) + hits);
}
