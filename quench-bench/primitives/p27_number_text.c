// OPS_PER_ITER=10000
// C analogue of p27_number_text.js: the shortest text that reads back as the value, the usual C way: the fewest
// %.*g digits whose strtod gives the value back. Every value has a fraction, so %g writes it without an exponent.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static uint32_t seed = 49734321;
static uint32_t next(void) {
  seed ^= seed << 13;
  seed ^= seed >> 17;
  seed ^= seed << 5;
  return seed;
}

static int shortest(double value, char *text, size_t size) {
  for (int digits = 1; digits <= 17; digits++) {
    int length = snprintf(text, size, "%.*g", digits, value);
    if (strtod(text, NULL) == value) return length;
  }
  return 0;
}

static char text[32];

static void run_iter(void) {
  for (int k = 0; k < 10000; k++) {
    uint32_t whole = next() & 0xfffff;
    uint32_t fraction = (next() & 0xfffffff) | 1;
    shortest(1.0 + whole + fraction / 268435456.0, text, sizeof text);
  }
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  for (long i = 0; i < n; i++) run_iter();
  printf("p27_number_text %s\n", text);
  return 0;
}
