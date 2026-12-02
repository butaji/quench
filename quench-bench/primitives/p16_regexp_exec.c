// OPS_PER_ITER=1000000
// C analogue of p16_regexp_exec.js: hand-written matchers for the same four patterns and the same whitespace replace, over the same inputs, with the same checksum mixing.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")
#define LIT(x) (x), ((int32_t)(sizeof(x) - 1))

static const char *const inputs[10] = {
  "uggc://jjj.snprobbx.pbz/ybtva.cuc",
  "Zbmvyyn/5.0 (Jvaqbjf; H; Jvaqbjf AG 5.1; ra-HF) NccyrJroXvg/528.9 Puebzr/2.0.157.0 Fnsnev/528.9",
  "qqqq, ZZZ q, llll  ",
  "pyvpx 123 vachggrkg QBZPbageby ybnqrq",
  "Fubpxjnir Synfu 9.0  e115",
  "  leading and trailing   spaces  ",
  "/ZlFcnprUbzrcntr/Vaqrk-FvgrUbzr,10000000",
  "ybnqrq first then pbzcyrgr",
  "x=1&y=22; sevraqfgre_ynat=abc",
  "CersreerqPhygher=ra-HF; Fnsnev/528.9"
};

static int32_t is_alpha(char c) { return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z'); }
static int32_t is_digit(char c) { return c >= '0' && c <= '9'; }
static int32_t is_space(char c) {
  return c == ' ' || c == '\t' || c == '\n' || c == '\v' || c == '\f' || c == '\r';
}

/* True when lit (length m) occurs in s (length n) at position i. */
static int32_t lit_at(const char *s, int32_t n, int32_t i, const char *lit, int32_t m) {
  if (i + m > n) return 0;
  for (int32_t k = 0; k < m; k++)
    if (s[i + k] != lit[k]) return 0;
  return 1;
}

/* /uggc:\/\// : leftmost literal occurrence, or -1. */
static int32_t NOINL match_literal(const char *s, int32_t n, const char *lit, int32_t m) {
  for (int32_t i = 0; i < n; i++)
    if (lit_at(s, n, i, lit, m)) return i;
  return -1;
}

/* /[A-Za-z]+[0-9]+/ : leftmost start, greedy runs; *len receives the match length. */
static int32_t NOINL match_class(const char *s, int32_t n, int32_t *len) {
  for (int32_t i = 0; i < n; i++) {
    int32_t j = i;
    while (j < n && is_alpha(s[j])) j++;
    if (j == i) continue;
    int32_t k = j;
    while (k < n && is_digit(s[k])) k++;
    if (k > j) {
      *len = k - i;
      return i;
    }
  }
  *len = 0;
  return -1;
}

/* /ybnqrq|pbzcyrgr/ : leftmost position where either alternative matches, or -1. */
static int32_t NOINL match_alt(const char *s, int32_t n) {
  for (int32_t i = 0; i < n; i++)
    if (lit_at(s, n, i, LIT("ybnqrq")) || lit_at(s, n, i, LIT("pbzcyrgr"))) return i;
  return -1;
}

/* /Fnsnev\/(\d+\.\d+)/ : match index, capture length in *cap_len. */
static int32_t NOINL match_capture(const char *s, int32_t n, int32_t *cap_len) {
  for (int32_t i = 0; i < n; i++) {
    if (!lit_at(s, n, i, LIT("Fnsnev/"))) continue;
    int32_t p = i + (int32_t)(sizeof("Fnsnev/") - 1);
    int32_t d1 = p;
    while (p < n && is_digit(s[p])) p++;
    if (p == d1 || p >= n || s[p] != '.') continue;
    p++;
    int32_t d2 = p;
    while (p < n && is_digit(s[p])) p++;
    if (p == d2) continue;
    *cap_len = p - d1;
    return i;
  }
  *cap_len = 0;
  return -1;
}

/* Length of s.replace(/\s+/g, "_"): each non-space char emits 1, each space run emits 1. */
static int32_t NOINL replaced_ws_len(const char *s, int32_t n) {
  int32_t out = 0;
  int32_t prev_space = 0;
  for (int32_t i = 0; i < n; i++) {
    int32_t sp = is_space(s[i]);
    out += (sp && prev_space) ? 0 : 1;
    prev_space = sp;
  }
  return out;
}

static uint32_t mix(uint32_t h, int32_t v) { return h * 31u + (uint32_t)v; }

static int32_t run_iter(void) {
  int32_t lens[10];
  for (int32_t k = 0; k < 10; k++) lens[k] = (int32_t)strlen(inputs[k]);
  ESCAPE(inputs);
  ESCAPE(lens);
  uint32_t h = 0;
  for (int32_t r = 0; r < 200000; r++) {
    BODY_BARRIER();
    int32_t k = r % 10;
    const char *s = inputs[k];
    int32_t n = lens[k];
    int32_t len2 = 0, cap4 = 0;
    int32_t m1 = match_literal(s, n, LIT("uggc://"));
    h = mix(h, m1);
    int32_t m2 = match_class(s, n, &len2);
    h = mix(h, m2);
    h = mix(h, len2);
    int32_t alt = match_alt(s, n);
    h = mix(h, alt >= 0 ? 1 : 0);
    int32_t m4 = match_capture(s, n, &cap4);
    h = mix(h, m4);
    h = mix(h, cap4);
    h = mix(h, replaced_ws_len(s, n));
  }
  return (int32_t)h;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p16_regexp_exec %d\n", (int32_t)sum);
  return 0;
}
