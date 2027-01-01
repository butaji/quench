// Montgomery reduction with 28-bit digits: u0 is the low product digit, then the modulus row is added with carry.
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>

#define MT 40
#define MT2 (2 * MT)
#define DV ((uint64_t)1 << 28)
#define DM (DV - 1)
#define MP 170607095ull

int main(int count, char **args) {
  uint64_t m[MT], x[MT2 + 8], sum = 0;
  long rounds = atol(args[1]);
  for (int k = 0; k < MT; k++) m[k] = (k * 7654321ull + 12345) & DM;
  for (long r = 0; r < rounds; r++) {
    for (int k = 0; k < MT; k++) x[k] = (k * 1234567ull + r * 7654321ull + 89) & DM;
    for (int k = MT; k < MT2 + 8; k++) x[k] = 0;
    for (int i = 0; i < MT; i++) {
      uint64_t u0 = (x[i] * MP) & DM, c = 0;
      for (int k = 0; k < MT; k++) {
        uint64_t v = u0 * m[k] + x[i + k] + c;
        x[i + k] = v & DM;
        c = v >> 28;
      }
      int j = i + MT;
      x[j] += c;
      while (x[j] >= DV) { x[j] -= DV; x[++j]++; }
    }
    int t = MT2 + 8;
    while (t > 0 && x[t - 1] == 0) t--;
    for (int k = MT; k < t; k++) sum = (sum * 31 + x[k]) & DM;
  }
  printf("%llu\n", (unsigned long long)sum);
}
