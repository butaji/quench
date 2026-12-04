// The p79 checksum: the text is n copies of "7" joined by commas, the parse yields n sevens, and the JS sums
// rows.length * 7 + lastIndexOf(7) = 7n + (n - 1) as int32. The C twin builds the same text and parses it back.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  char *buf = malloc((size_t)n * 2 + 2);
  size_t len = 0;
  for (long i = 0; i + 1 < n; i++) { buf[len++] = '7'; buf[len++] = ','; }
  buf[len++] = '7';
  buf[len] = 0;
  long count = 0, last = -1;
  for (size_t p = 0; p < len; p++) {
    if (buf[p] == '7' && (p == 0 || buf[p - 1] == ',' || buf[p - 1] == '[')) { last = count; count++; }
  }
  free(buf);
  uint32_t sum = (uint32_t)count * 7u + (uint32_t)last;
  printf("p79_startup_once %d\n", (int32_t)sum);
  return 0;
}
