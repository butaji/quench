// RegExp: the first-character scan of a pattern that begins with `#`: memchr over 300 bytes of texts that have none.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int count, char **args) {
  static char base[400], text[300];
  long sum = 0, rounds = atol(args[1]), r;
  int k, len = 0;
  while (len < 16 * 21) {
    memcpy(base + len, "abc 123 x_y (zz) 45,,", 21);
    len += 21;
  }
  for (r = 0; r < rounds; r++) {
    char *p;
    k = (int)(r % 7);
    memcpy(text, base + k * 3, 300);
    p = memchr(text, '#', 300);
    sum = (sum + (p == NULL ? 1 : p - text)) & 0xfffffff;
    __asm__ volatile("" : : "r"(text) : "memory");
  }
  printf("%ld\n", sum);
}
