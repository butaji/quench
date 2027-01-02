// The first character of a text that a table of 256 bytes has: two loads and two questions for each.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

__attribute__((noinline)) static long search(const uint8_t *text, long n, const uint8_t *in) {
  for (long i = 0; i < n; i++) if (in[text[i]]) return i;
  return -1;
}

int main(int count, char **args) {
  static uint8_t base[400], in[256];
  long sum = 0, rounds = atol(args[1]);
  for (int k = 0; k < 16; k++) memcpy(base + 21 * k, "abc 123 x_y (zz) 45,,", 21);
  for (const char *c = "ABCDEF#;<>"; *c; c++) in[(uint8_t)*c] = 1;
  for (long r = 0; r < rounds; r++) {
    long at = search(base + r % 7 * 3, 300, in);
    sum = (sum + (at < 0 ? 1 : at)) & 0xfffffff;
  }
  printf("%ld\n", sum);
}
