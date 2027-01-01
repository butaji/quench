// The same objects as plain structs: one per round, built from its three numbers and added to the total.
#include <stdio.h>
#include <stdlib.h>
#include <math.h>

typedef struct {
  double x, y, z;
} Triple;

int main(int count, char **args) {
  long rounds = atol(args[1]);
  double total = 0;
  for (long k = 0; k < rounds; k++) {
    Triple t = {(double)((k * 37) % 101), (double)((k * 53) % 103) + 0.5, (double)(k % 7)};
    total += t.x + t.y + t.z;
  }
  printf("%.0f\n", floor(total));
}
