// The object is made in place and used at once: the constructor's three stores, no call, no allocation.
#include <stdio.h>
#include <stdlib.h>

typedef struct Point {
  long x, y, z;
} Point;

static void initialize(Point *p, long x, long y, long z) {
  p->x = x;
  p->y = y;
  p->z = z;
}

int main(int count, char **args) {
  long rounds = atol(args[1]), sum = 0;
  for (long r = 0; r < rounds; r++)
    for (long k = 0; k < 8; k++) {
      Point p;
      initialize(&p, r + k, k * 3 + 1, sum % 1009);
      sum = (sum + p.x + p.y * 2 + p.z) % 1000003;
    }
  printf("%ld\n", sum);
}
