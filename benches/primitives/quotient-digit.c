// Crypto's Montgomery reduce: each digit of a long number gets a multiple of the modulus added, one long number times one digit, then carries.
#include <stdio.h>
#include <stdlib.h>
#define DB 28
#define DM 0xfffffff
#define DV (1L << DB)

static void mont_reduce(const long *m, int mt, long *x, int *xt, long mp) {
  long mpl = mp & 0x7fff, mph = mp >> 15, um = (1L << (DB - 15)) - 1;
  int i, j;
  long u0, c, l;
  while (*xt <= 2 * mt) x[(*xt)++] = 0;
  for (i = 0; i < mt; ++i) {
    j = (int)(x[i] & 0x7fff);
    u0 = (j * mpl + (((j * mph + (x[i] >> 15) * mpl) & um) << 15)) & DM;
    j = i + mt;
    c = 0;
    for (int k = 0; k < mt; ++k) {
      l = u0 * m[k] + x[i + k] + c;
      c = l >> DB;
      x[i + k] = l & DM;
    }
    x[j] += c;
    while (x[j] >= DV) { x[j] -= DV; x[++j]++; }
  }
  for (i = 0; i < mt; ++i) x[i] = x[i + mt];
  *xt -= mt;
}

int main(int count, char **args) {
  long m[64], x[160], sum = 0, rounds = atol(args[1]), r;
  int xt = 40, i;
  for (i = 0; i < 40; i++) {
    m[i] = (i * 7654321L + 12345) & DM;
    x[i] = (i * 1234567L + 89) & DM;
  }
  m[0] |= 1;
  for (r = 0; r < rounds; r++) mont_reduce(m, 40, x, &xt, 0x5a3c9e7L);
  for (i = 0; i < xt; i++) sum = (sum + x[i]) & DM;
  printf("%ld\n", sum);
}
