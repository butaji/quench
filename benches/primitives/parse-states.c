// Parse states: the Earley conf sets reduced to one loop: per position an integer vector whose entries v[i+5] chain its states (-2 is "not in the set"),
// states offered to a set (adjoin), the new ones merged into the old chain after a wave, then walked. One step is one state offered.
#include <stdio.h>
#include <stdlib.h>

#define S 64
#define P 8
#define W 3
#define J 40

static int sets[P][S + 6];

static void adjoin(int *v, int i) {
  if (v[i + 5] != -2) return;
  int tail = v[3];
  v[i + 5] = -1;
  v[tail + 5] = i;
  v[3] = i;
}
static void merge(int *v) {
  v[v[1] + 5] = v[4];
  v[1] = v[3];
  v[3] = -1;
  v[4] = -1;
}

int main(int count, char **args) {
  long rounds = atol(args[1]), sum = 0, steps = 0, links = 0;
  for (long r = 0; r < rounds; r++) {
    for (int q = 0; q < P; q++) {
      for (int i = 0; i < S + 6; i++) sets[q][i] = -2;
      sets[q][1] = -3, sets[q][2] = -1, sets[q][3] = -1, sets[q][4] = -1;
    }
    for (long k = 0; k < W * J * P; k++) {
      int q = k % P, j = (k / P) % J, w = k / (P * J);
      adjoin(sets[q], (j * 17 + q * 9 + w * 23 + r * 5) % S);
      steps++;
      if (j == J - 1 && sets[q][3] != -1) merge(sets[q]);
    }
    for (int q = 0; q < P; q++)
      for (int i = sets[q][2]; i >= 0; i = sets[q][i + 5]) {
        sum = (sum * 3 + i) % 1000003;
        links++;
      }
  }
  printf("%ld\n", (sum + steps + links * 7) % 1000003);
}
