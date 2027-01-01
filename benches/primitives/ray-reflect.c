// The same reflection as plain structs by value: normalize twice, reflect, subtract, and add the dot product.
// One step is one of those four operations; four steps per round.
#include <stdio.h>
#include <stdlib.h>
#include <math.h>

typedef struct {
  double x, y, z;
} Vector;

static double dot(Vector v, Vector w) { return v.x * w.x + v.y * w.y + v.z * w.z; }
static Vector normalize(Vector v) {
  double m = sqrt(v.x * v.x + v.y * v.y + v.z * v.z);
  return (Vector){v.x / m, v.y / m, v.z / m};
}
static Vector scale(Vector v, double f) { return (Vector){v.x * f, v.y * f, v.z * f}; }
static Vector add(Vector v, Vector w) { return (Vector){v.x + w.x, v.y + w.y, v.z + w.z}; }
static Vector subtract(Vector v, Vector w) { return (Vector){v.x - w.x, v.y - w.y, v.z - w.z}; }

int main(int count, char **args) {
  long rounds = atol(args[1]);
  double sum = 0;
  for (long k = 0; k < rounds; k++) {
    Vector V = normalize((Vector){(k * 37 % 101) / 50.5 - 1, (k * 53 % 103) / 51.5 - 1, -1});
    Vector N = normalize((Vector){(k * 29 % 97) / 48.5 - 1, (k * 31 % 89) / 44.5 - 1, 0.5 + (double)(k % 3)});
    double c1 = -dot(N, V);
    Vector R = add(scale(N, 2 * c1), V);
    Vector D = subtract(R, V);
    sum += dot(D, N);
  }
  printf("%.0f\n", floor(sum * 1000));
}
