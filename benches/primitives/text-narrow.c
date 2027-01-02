// Units of 16 bits, all below 128, become bytes: asked and narrowed in one walk.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

__attribute__((noinline)) static int narrow(uint8_t *to, const uint16_t *from, int n) {
  unsigned any = 0;
  for (int i = 0; i < n; i++) {
    any |= from[i];
    to[i] = (uint8_t)from[i];
  }
  return any < 128;
}

int main(int count, char **args) {
  static uint16_t text[1100];
  static uint8_t part[848];
  long sum = 0, rounds = atol(args[1]);
  text[0] = 0x20ac;
  for (int i = 0; i < 1050; i++) text[i + 1] = "abc 123 x_y (zz) 45,,"[i % 21];
  for (long r = 0; r < rounds; r++) {
    if (narrow(part, text + 1 + r % 7, 848)) sum = (sum + part[r % 848]) & 0xfffffff;
  }
  printf("%ld\n", sum);
}
