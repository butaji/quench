// The V8 v7 program Crypto in C: RSA with a 1024 bit key, as in bench/v8v7/crypto.js. The same steps on the same 28 bit digits (HAC 14: Montgomery for powers, 14.20 to
// divide), the same padding from the same random numbers, so the same encrypted number. A product of two digits is one multiplication, as C has 64 bits for it.
//   crypto ROUNDS          encrypts ROUNDS times, then decrypts ROUNDS times, and checks the text. `crypto -1` prints the encrypted number.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { BITS = 28, BASE = 1 << BITS, MASK = BASE - 1, MOST = 80, WINDOW = 6 };
typedef struct { int n; uint32_t at[MOST]; } Number;     // no leading zeros, never below zero
typedef struct { Number n, d, p, q, dp, dq, coeff; uint32_t e; } Key;
typedef struct { const Number *m; uint32_t inverse; } Montgomery;

static const char *const KEY[] = {
    "a5261939975948bb7a58dffe5ff54e65f0498f9175f5a09288810b8975871e99af3b5dd94057b0fc07535f5f97444504"
    "fa35169d461d0d30cf0192e307727c065168c788771c561a9400fb49175e9e6aa4e23fe11af69e9412dd23b0cb6684c4"
    "c2429bce139e848ab26d0829073351f4acd36074eafd036a5eb83359d2a698d3",
    "8e9912f6d3645894e8d38cb58c0db81ff516cf4c7e5a14c7f1eddb1459d2cded4d8d293fc97aee6aefb861859c8b6a3d"
    "1dfe710463e1f9ddc72048c09751971c4a580aa51eb523357a3cc48d31cfad1d4a165066ed92d4748fb6571211da5cb1"
    "4bc11b6e2df7c1a559e6d5ac1cd5c94703a22891464fba23d0d965086277a161",
    "d090ce58a92c75233a6486cb0a9209bf3583b64f540c76f5294bb97d285eed33aec220bde14b2417951178ac152ceab6"
    "da7090905b478195498b352048f15e7d",
    "cab575dc652bb66df15a0359609d51d1db184750c00c6698b90ef3465c99655103edbf0d54c56aec0ce3c4d225923380"
    "92a126a0cc49f65a4a30d222b411e58f",
    "1a24bca8e273df2f0e47c199bbf678604e7df7215480c77c8db39f49b000ce2cf7500038acfff5433b7d582a01f1826e"
    "6f4d42e1c57f5e1fef7b12aabc59fd25",
    "3d06982efbbe47339e1f6d36b1216b8a741d410b0c662f54f7118b27b9a4ec9d914337eb39841d8666f3034408cf94f5"
    "b62f11c402fc994fe15a05493150d9fd",
    "3a3e731acd8960b7ff9eb81a7ff93bd1cfa74cbd56987db58b4594fb09c09084db1734c8143f98b602b981aaa9243ca2"
    "8deb69b5b280ee8dcee0fd2625e53250"};
static const char E[] = "10001";
static const char TEXT[] = "The quick brown fox jumped over the extremely lazy frog! Now is the time for all good men to come to the party.";

static void clamp(Number *a) { while (a->n > 0 && a->at[a->n - 1] == 0) a->n--; }
static int width(uint32_t x) { return x ? 32 - __builtin_clz(x) : 0; }
static int bit_length(const Number *a) { return a->n ? BITS * (a->n - 1) + width(a->at[a->n - 1]) : 0; }

static int compare(const Number *a, const Number *b) {
  if (a->n != b->n) return a->n - b->n;
  for (int i = a->n - 1; i >= 0; i--)
    if (a->at[i] != b->at[i]) return a->at[i] < b->at[i] ? -1 : 1;
  return 0;
}

// Digits of BITS bits from pieces of SIZE bits, the last one first.
static void from_pieces(Number *r, const unsigned char *s, int n, int size) {
  int shift = 0;
  r->n = 0;
  while (--n >= 0) {
    uint32_t x = s[n];
    if (shift == 0) r->at[r->n++] = x;
    else if (shift + size > BITS) {
      r->at[r->n - 1] |= (x & ((1u << (BITS - shift)) - 1)) << shift;
      r->at[r->n++] = x >> (BITS - shift);
    } else r->at[r->n - 1] |= x << shift;
    if ((shift += size) >= BITS) shift -= BITS;
  }
  clamp(r);
}

static void from_hex(Number *r, const char *s) {
  unsigned char pieces[MOST * 8];
  int n = (int)strlen(s);
  for (int i = 0; i < n; i++) pieces[i] = (unsigned char)(s[i] <= '9' ? s[i] - '0' : s[i] - 'a' + 10);
  from_pieces(r, pieces, n, 4);
}

static uint32_t bits_at(const Number *a, int at, int size) {
  int i = at / BITS, s = at % BITS;
  uint32_t x = i < a->n ? a->at[i] >> s : 0;
  if (s + size > BITS && i + 1 < a->n) x |= a->at[i + 1] << (BITS - s);
  return x & ((1u << size) - 1);
}

static void to_hex(char *to, const Number *a) {
  int n = (bit_length(a) + 3) / 4;
  n += n & 1;
  for (int i = 0; i < n; i++) to[i] = "0123456789abcdef"[bits_at(a, 4 * (n - 1 - i), 4)];
  to[n] = 0;
}

static void add(const Number *a, const Number *b, Number *r) {
  uint32_t c = 0;
  int i = 0, n = a->n > b->n ? a->n : b->n;
  for (; i < n; i++) {
    c += (i < a->n ? a->at[i] : 0) + (i < b->n ? b->at[i] : 0);
    r->at[i] = c & MASK;
    c >>= BITS;
  }
  r->n = n;
  if (c) r->at[r->n++] = c;
}

// A is no less than B.
static void subtract(const Number *a, const Number *b, Number *r) {
  int32_t c = 0;
  int i = 0;
  for (; i < b->n; i++) {
    c += (int32_t)a->at[i] - (int32_t)b->at[i];
    r->at[i] = (uint32_t)c & MASK;
    c >>= BITS;
  }
  for (; i < a->n; i++) {
    c += (int32_t)a->at[i];
    r->at[i] = (uint32_t)c & MASK;
    c >>= BITS;
  }
  r->n = a->n;
  clamp(r);
}

// to[0..n) += a[0..n) * x, gives what goes on.
static uint32_t add_product(const uint32_t *restrict a, uint32_t x, uint32_t *restrict to, uint32_t c, int n) {
  for (int i = 0; i < n; i++) {
    uint64_t v = (uint64_t)a[i] * x + to[i] + c;
    to[i] = (uint32_t)v & MASK;
    c = (uint32_t)(v >> BITS);
  }
  return c;
}

static void multiply(const Number *a, const Number *b, Number *r) {
  r->n = a->n + b->n;
  memset(r->at, 0, sizeof *r->at * (size_t)a->n);
  for (int i = 0; i < b->n; i++) r->at[i + a->n] = add_product(a->at, b->at[i], r->at + i, 0, a->n);
  clamp(r);
}

// Each product of two different digits is made once and taken twice.
static void square(const Number *a, Number *r) {
  int n = a->n;
  r->n = 2 * n;
  memset(r->at, 0, sizeof *r->at * (size_t)r->n);
  for (int i = 0; i < n; i++) {
    uint64_t v = (uint64_t)a->at[i] * a->at[i] + r->at[2 * i], twice = 2 * (uint64_t)a->at[i];
    r->at[2 * i] = (uint32_t)v & MASK;
    v >>= BITS;
    for (int k = i + 1; k < n; k++) {
      v += twice * a->at[k] + r->at[i + k];
      r->at[i + k] = (uint32_t)v & MASK;
      v >>= BITS;
    }
    for (int k = i + n; v; k++) {
      v += r->at[k];
      r->at[k] = (uint32_t)v & MASK;
      v >>= BITS;
    }
  }
  clamp(r);
}

static void shift_left(const Number *a, int s, Number *r) {
  uint32_t c = 0;
  for (int i = 0; i < a->n; i++) {
    uint32_t x = a->at[i];
    r->at[i] = (x << s & MASK) | c;
    c = x >> (BITS - s);
  }
  r->n = a->n;
  if (c) r->at[r->n++] = c;
}

// R = A mod M
static void remainder_of(const Number *a, const Number *m, Number *r) {
  if (compare(a, m) < 0) { *r = *a; return; }
  Number y;
  int s = BITS - width(m->at[m->n - 1]), n = m->n;
  shift_left(m, s, &y);
  shift_left(a, s, r);
  uint64_t top = y.at[n - 1], next = n > 1 ? y.at[n - 2] : 0;
  r->at[r->n] = 0;
  for (int j = r->n - n; j >= 0; j--) {
    uint32_t *at = r->at + j;
    uint64_t two = ((uint64_t)at[n] << BITS) | at[n - 1], q = two / top, rest = two % top;
    while (q >= BASE || (n > 1 && rest < BASE && q * next > ((rest << BITS) | at[n - 2]))) { q--; rest += top; if (rest >= BASE) break; }
    int64_t c = 0;
    for (int i = 0; i < n; i++) {
      c += (int64_t)at[i] - (int64_t)(q * y.at[i]);
      at[i] = (uint32_t)c & MASK;
      c >>= BITS;
    }
    c += at[n];
    at[n] = 0;
    if (c < 0) {
      uint32_t over = 0;
      for (int i = 0; i < n; i++) {
        over += at[i] + y.at[i];
        at[i] = over & MASK;
        over >>= BITS;
      }
    }
  }
  r->n = n;
  if (s) for (int i = 0; i < n; i++) r->at[i] = (r->at[i] >> s) | (i + 1 < n ? r->at[i + 1] << (BITS - s) & MASK : 0);
  clamp(r);
}

static Montgomery montgomery(const Number *m) {
  uint32_t x = m->at[0], y = x & 3;
  for (int i = 0; i < 4; i++) y *= 2 - x * y;     // each step doubles the bits that are right
  return (Montgomery){m, (0u - y) & MASK};
}

static void reduce(const Montgomery *z, Number *x) {
  int n = z->m->n;
  while (x->n <= 2 * n) x->at[x->n++] = 0;
  for (int i = 0; i < n; i++) {
    uint32_t c = add_product(z->m->at, x->at[i] * z->inverse & MASK, x->at + i, 0, n);
    for (int k = i + n; c; k++) {
      c += x->at[k];
      x->at[k] = c & MASK;
      c >>= BITS;
    }
  }
  x->n -= n;
  memmove(x->at, x->at + n, sizeof *x->at * (size_t)x->n);
  clamp(x);
  if (compare(x, z->m) >= 0) subtract(x, z->m, x);
}

static void convert(const Montgomery *z, const Number *x, Number *r) {
  Number far;
  int n = z->m->n;
  memset(far.at, 0, sizeof *far.at * (size_t)n);
  memcpy(far.at + n, x->at, sizeof *x->at * (size_t)x->n);
  far.n = x->n + n;
  remainder_of(&far, z->m, r);
}

static void swap(Number **a, Number **b) { Number *t = *a; *a = *b; *b = t; }

// R = X^E mod M for a short E: square and multiply
static void power_short(const Number *x, uint32_t e, const Number *m, Number *r) {
  Montgomery z = montgomery(m);
  Number base, one, two, *a = &one, *b = &two;
  convert(&z, x, &base);
  *a = base;
  for (int i = width(e) - 2; i >= 0; i--) {
    square(a, b);
    reduce(&z, b);
    if (e >> i & 1) { multiply(b, &base, a); reduce(&z, a); } else swap(&a, &b);
  }
  reduce(&z, a);
  *r = *a;
}

// The same for a long E: up to WINDOW bits at once, with the odd powers made first.
static void power(const Number *x, const Number *e, const Number *m, Number *r) {
  Montgomery z = montgomery(m);
  Number odd[1 << (WINDOW - 1)], one, two, *a = &one, *b = &two;
  int bits = bit_length(e), k = bits < 18 ? 1 : bits < 48 ? 3 : bits < 144 ? 4 : bits < 768 ? 5 : 6, begun = 0;
  convert(&z, x, &odd[0]);
  square(&odd[0], &two);
  reduce(&z, &two);
  for (int i = 1; i < 1 << (k - 1); i++) { multiply(&two, &odd[i - 1], &odd[i]); reduce(&z, &odd[i]); }
  for (int i = bits - 1; i >= 0;) {
    if (!bits_at(e, i, 1)) { square(a, b); reduce(&z, b); swap(&a, &b); i--; continue; }
    int size = i + 1 < k ? i + 1 : k;
    uint32_t w = bits_at(e, i - size + 1, size);
    while (!(w & 1)) { w >>= 1; size--; }
    if (!begun) { *a = odd[w >> 1]; begun = 1; }
    else {
      for (int s = 0; s < size; s++) { square(a, b); reduce(&z, b); swap(&a, &b); }
      multiply(a, &odd[w >> 1], b);
      reduce(&z, b);
      swap(&a, &b);
    }
    i -= size;
  }
  reduce(&z, a);
  *r = *a;
}

// RANDOM: what the program puts in the place of Math.random fills the pool, and that begins an arcfour.
static uint32_t seed = 49734321;
static uint32_t random28(void) {
  seed = (seed + 0x7ed55d16) + (seed << 12);
  seed = (seed ^ 0xc761c23c) ^ (seed >> 19);
  seed = (seed + 0x165667b1) + (seed << 5);
  seed = (seed + 0xd3a2646c) ^ (seed << 9);
  seed = (seed + 0xfd7046c5) + (seed << 3);
  seed = (seed ^ 0xb55a4f09) ^ (seed >> 16);
  return seed & 0xfffffff;
}
static unsigned char pool[256], state[256], state_i, state_j;
static void stir(int at) { uint32_t now = (uint32_t)1122926989487; for (int i = 0; i < 4; i++) pool[at + i] ^= (unsigned char)(now >> (8 * i)); }
static void random_begins(void) {
  for (int i = 0; i < 256; i += 2) { uint32_t t = random28() >> 12; pool[i] = (unsigned char)(t >> 8); pool[i + 1] = (unsigned char)t; }
  stir(0);
  stir(4);
  for (int i = 0; i < 256; i++) state[i] = (unsigned char)i;
  for (int i = 0, j = 0; i < 256; i++) {
    unsigned char t = state[i];
    j = (j + t + pool[i]) & 255;
    state[i] = state[j];
    state[j] = t;
  }
}
static unsigned char random_byte(void) {
  unsigned char t = state[++state_i];
  state_j += t;
  state[state_i] = state[state_j];
  state[state_j] = t;
  return state[(unsigned char)(t + state[state_i])];
}

static void key_read(Key *k) {
  Number *to[] = {&k->n, &k->d, &k->p, &k->q, &k->dp, &k->dq, &k->coeff};
  for (int i = 0; i < 7; i++) from_hex(to[i], KEY[i]);
  k->e = (uint32_t)strtoul(E, NULL, 16);
}

static void encrypt(char *to) {
  Key k;
  key_read(&k);
  unsigned char block[256];
  int n = (bit_length(&k.n) + 7) >> 3, text = (int)sizeof TEXT - 1, at = n - text;
  memcpy(block + at, TEXT, (size_t)text);
  block[--at] = 0;
  while (at > 2) { unsigned char x; do x = random_byte(); while (!x); block[--at] = x; }
  block[--at] = 2;
  block[--at] = 0;
  Number m, c;
  from_pieces(&m, block, n, 8);
  power_short(&m, k.e, &k.n, &c);
  to_hex(to, &c);
}

static int decrypt(const char *from) {
  Key k;
  key_read(&k);
  Number c, a, xp, xq;
  from_hex(&c, from);
  remainder_of(&c, &k.p, &a);
  power(&a, &k.dp, &k.p, &xp);
  remainder_of(&c, &k.q, &a);
  power(&a, &k.dq, &k.q, &xq);
  while (compare(&xp, &xq) < 0) add(&xp, &k.p, &xp);
  subtract(&xp, &xq, &xp);
  multiply(&xp, &k.coeff, &a);
  remainder_of(&a, &k.p, &xp);
  multiply(&xp, &k.q, &a);
  add(&a, &xq, &a);
  // Behind 0 and 2 stands what is random, and behind the next 0 the text.
  char text[256];
  int i = ((bit_length(&k.n) + 7) >> 3) - 1, n = 0;
  if (bits_at(&a, 8 * i, 8) || bits_at(&a, 8 * --i, 8) != 2) return 0;
  while (bits_at(&a, 8 * --i, 8)) if (!i) return 0;
  while (--i >= 0) text[n++] = (char)bits_at(&a, 8 * i, 8);
  text[n] = 0;
  return !strcmp(text, TEXT);
}

int main(int argc, char **argv) {
  char hidden[MOST * 8];
  int rounds = argc > 1 ? atoi(argv[1]) : 1;
  if (!rounds) return 0;
  random_begins();
  for (int i = 0; i < abs(rounds); i++) encrypt(hidden);
  if (rounds < 0) return puts(hidden), 0;
  for (int i = 0; i < rounds; i++) if (!decrypt(hidden)) return 1;
  puts("Crypto 2");
  return 0;
}
