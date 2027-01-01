// Digit shifts of a 40-digit number with 28-bit digits: down 3 digits, left 45 bits, right 45 bits, each result clamped of top zeros.
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>

#define DB 28
#define DM 0xfffffffu
#define T 40

static int clamp(const uint32_t *a, int t) {
  while (t > 0 && a[t - 1] == 0) t--;
  return t;
}

static int dr_shift(const uint32_t *a, int t, int n, uint32_t *r) {
  for (int i = n; i < t; i++) r[i - n] = a[i];
  return t - n > 0 ? t - n : 0;
}

static int l_shift(const uint32_t *a, int t, int n, uint32_t *r) {
  int bs = n % DB, cbs = DB - bs, ds = n / DB;
  uint32_t bm = (1u << cbs) - 1, c = 0;
  for (int i = t - 1; i >= 0; i--) {
    r[i + ds + 1] = (a[i] >> cbs) | c;
    c = (a[i] & bm) << bs;
  }
  for (int i = ds - 1; i >= 0; i--) r[i] = 0;
  r[ds] = c;
  return clamp(r, t + ds + 1);
}

static int r_shift(const uint32_t *a, int t, int n, uint32_t *r) {
  int ds = n / DB;
  if (ds >= t) return 0;
  int bs = n % DB, cbs = DB - bs;
  uint32_t bm = (1u << bs) - 1;
  r[0] = a[ds] >> bs;
  for (int i = ds + 1; i < t; i++) {
    r[i - ds - 1] |= (a[i] & bm) << cbs;
    r[i - ds] = a[i] >> bs;
  }
  return clamp(r, t - ds);
}

int main(int count, char **args) {
  uint32_t a[T], d[2 * T], l[2 * T], s[2 * T];
  uint64_t sum = 0;
  long rounds = atol(args[1]);
  for (long q = 0; q < rounds; q++) {
    for (int i = 0; i < T; i++) a[i] = (i * 7654321ull + q * 1234567ull + 12345) & DM;
    if (q % 2 == 1) a[T - 1] = 0;
    int ta = clamp(a, T);
    int td = dr_shift(a, ta, 3, d);
    int tl = l_shift(a, ta, 45, l);
    int ts = r_shift(a, ta, 45, s);
    for (int i = 0; i < td; i++) sum = (sum * 31 + d[i]) & DM;
    for (int i = 0; i < tl; i++) sum = (sum * 31 + l[i]) & DM;
    for (int i = 0; i < ts; i++) sum = (sum * 31 + s[i]) & DM;
  }
  printf("%llu\n", (unsigned long long)sum);
}
