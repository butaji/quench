// The same as vector-class.c: no vector is ever made, and a default never counts, as 0.0 is what stands for none.
#include <stdio.h>
#include <stdlib.h>

typedef struct {
  double x, y, z;
} Vector;

int main(int count, char **args) {
  Vector p = {0.5, 1.5, 2.5}, v = {0.1, 0.2, 0.3};
  double sum = 0;
  long rounds = atol(args[1]);
  for (long i = 0; i < rounds; i++) {
    p.x = (p.x + v.x) * 0.999, p.y = (p.y + v.y) * 0.999, p.z = (p.z + v.z) * 0.999;
    sum += p.x * v.x + p.y * v.y + p.z * v.z;
  }
  printf("%.0f\n", __builtin_floor(sum));
}
