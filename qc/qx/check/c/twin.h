#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
static long long work, loops, passes;
#ifdef PLAIN
#define W ((void)0)
#define ENTER W
#define PASS W
#else
#define W work++
#define ENTER loops++
#define PASS passes++
#endif
#define ADD(a, b) (W, (a) + (b))
#define SUB(a, b) (W, (a) - (b))
#define MUL(a, b) (W, (a) * (b))
#define FADD ADD
#define FSUB SUB
#define FMUL MUL
#define FDIV(a, b) (W, (a) / (b))
#define LT(a, b) (W, (a) < (b))
#define GE(a, b) (W, (a) >= (b))
#define EQ(a, b) (W, (a) == (b))
#define AND(a, b) (W, (a) && (b))
#define OR(a, b) (W, (a) || (b))
#define CALL(f) (W, (f))
#define TRUE(p) (W, (p) != 0)
#define FLAG(t) (t)
#define IF(t) if (W, (t))
#define WHILE(t) while (PASS, W, W, (t))
#define FOR(i, lo, hi) for (NUM i = (ENTER, lo); W, W, i <= (hi); PASS, W, W, i++)
#define DOWN(i, hi, lo) for (NUM i = (ENTER, hi); W, W, i >= (lo); PASS, W, W, i--)
static void told(void) { if (getenv("WORK")) printf("%lld %lld %lld\n", work, loops, passes); }
#define MOST(a, b) most(a, b)
#define LEAST(a, b) least(a, b)
#define SIZE(a) size(a)
static void show_real(double x) { if (x != x) puts("nan"); else printf("%.17g\n", x); told(); }
#ifdef WHOLE
typedef int64_t NUM;
static void show(NUM x) { printf("%lld\n", (long long)x); told(); }
#define MOD(a, b) (W, (a) % (b))
#define DIV(a, b) (W, (a) / (b))
#define BAND(a, b) (W, (a) & (b))
#define BOR(a, b) (W, (a) | (b))
#define XOR(a, b) (W, (a) ^ (b))
#define SHL(a, b) (W, (a) << (b))
#define SHR(a, b) (W, (a) >> (b))
#define PICK(t, a, b) (W, (t) ? (a) : (b))
#define REAL(a) (W, (double)(a))
#ifdef LUA
typedef int64_t NUMBER;
#define REM MOD
#define HALF(a) DIV(a, 2)
#else
typedef double NUMBER;
#define REM(a, b) (W, fmod(a, b))
#define HALF(a) FDIV(a, 2.0)
#endif
#elif defined LUA
typedef int64_t NUM;
static void say(const char *t, NUM x, const char *u) { printf("%s%lld%s", t, (long long)x, u); }
static NUM most(NUM a, NUM b) { W; W; return a < b ? b : a; }
static NUM least(NUM a, NUM b) { W; W; return b < a ? b : a; }
static NUM size(NUM a) { W; W; if (a < 0) { W; return -a; } return a; }
static void show(NUM x) { printf("%lld\n", (long long)x); told(); }
static NUM mod(NUM a, NUM b) { W; W; W; NUM r = a % b; if (r < 0) { W; return r + b; } return r; }
static NUM div_(NUM a, NUM b) { W; W; W; W; W; NUM q = a / b; if (a - q * b < 0) { W; return q - 1; } return q; }
#define MOD(a, b) mod(a, b)
#define DIV(a, b) div_(a, b)
#define MODV(a, b) (W, W, mod(a, b))
#define DIVV(a, b) (W, W, div_(a, b))
#define BAND(a, b) (W, (a) & (b))
#define BOR(a, b) (W, (a) | (b))
#define XOR(a, b) (W, (a) ^ (b))
#define SHL(a, b) (W, (a) << (b))
#define SHR(a, b) (W, W, (NUM)((uint64_t)(a) >> (b)))
#else
typedef double NUM;
static void say(const char *t, NUM x, const char *u) { printf("%s%.17g%s", t, x, u); }
static NUM most(NUM a, NUM b) { W; W; W; if (b < a) return a; W; W; if (a < b) return b; W; W; if (a != b) { W; return a + b; } W; W; if (a == 0) { W; return a + b; } return a; }
static NUM least(NUM a, NUM b) { W; W; W; if (a < b) return a; W; W; if (b < a) return b; W; W; if (a != b) { W; return a + b; } W; W; if (a == 0) { W; W; W; W; return -(-a + -b); } return a; }
static NUM size(NUM a) { W; W; if (a <= 0) { W; return 0 - a; } return a; }
#define show show_real
static int32_t low(double x) { W; W; W; W; W; if (x > -0x1p63 && x < 0x1p63) return (int32_t)(int64_t)x; W; W; x = fmod(x, 0x1p32); return x != x ? 0 : (int32_t)(int64_t)x; }
#define MOD(a, b) (W, fmod(a, b))
#define DIV(a, b) (W, W, floor((double)(a) / (b)))
#define MODV MOD
#define DIVV DIV
#define BITS(e) (W, W, W, W, (double)(int32_t)(e))
#define BAND(a, b) BITS(low(a) & low(b))
#define BOR(a, b) BITS(low(a) | low(b))
#define XOR(a, b) BITS(low(a) ^ low(b))
#define SHL(a, b) BITS((uint32_t)low(a) << (b))
#define SHR(a, b) (W, W, W, (double)((uint32_t)low(a) >> (b)))
#endif
