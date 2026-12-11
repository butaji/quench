// OPS_PER_ITER=960000
// C analogue of p15_string_build.js: char buffers with explicit memcpy copies and strcmp comparisons.
// The concatenation ping-pongs between two buffers, as JS allocates a fresh string per concatenation.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

enum { NAME_LEN = 8, HALF_LEN = 4 };

static char NOINL sc_char_of(int32_t n) { return (char)(97 + n % 26); }

static int32_t run_iter(void) {
  uint32_t acc = 0;
  char a[NAME_LEN + 1], b[NAME_LEN + 1];
  char head[HALF_LEN + 1], tail[HALF_LEN + 1], joined[NAME_LEN + 1];
  for (int32_t r = 0; r < 40000; r++) {
    BODY_BARRIER();
    char *cur = a, *nxt = b;
    cur[0] = '\0';
    size_t len = 0;
    for (int32_t k = 0; k < NAME_LEN; k++) {
      char c = sc_char_of(r + k * 3);
      memcpy(nxt, cur, len);
      nxt[len] = c;
      nxt[len + 1] = '\0';
      len++;
      char *t = cur;
      cur = nxt;
      nxt = t;
    }
    ESCAPE(cur);
    memcpy(head, cur, HALF_LEN);
    head[HALF_LEN] = '\0';
    memcpy(tail, cur + HALF_LEN, len - HALF_LEN);
    tail[HALF_LEN] = '\0';
    memcpy(joined, head, HALF_LEN);
    memcpy(joined + HALF_LEN, tail, HALF_LEN);
    joined[NAME_LEN] = '\0';
    if (strcmp(joined, cur) == 0) acc = acc + 1u;
    if (strcmp(head, tail) == 0) acc = acc + 2u;
    if (strcmp(head, tail) < 0) acc = acc + (uint32_t)strlen(cur);
    acc = acc + (unsigned char)cur[r & 7];
    acc = acc + (unsigned char)joined[7 - (r & 7)];
    acc = acc + (uint32_t)strlen(head) + (uint32_t)strlen(tail);
  }
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p15_string_build %d\n", (int32_t)sum);
  return 0;
}
