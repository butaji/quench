#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
static long long work, loops, passes;
#define W work++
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
#define IF(t) if (W, (t))
#define ENTER loops++
#define WHILE(t) while (passes++, W, W, (t))
#define FOR(i, lo, hi) for (NUM i = (ENTER, lo); W, W, i <= (hi); passes++, W, W, i++)
#define DOWN(i, hi, lo) for (NUM i = (ENTER, hi); W, W, i >= (lo); passes++, W, W, i--)
static void told(void) { if (getenv("WORK")) printf("%lld %lld %lld\n", work, loops, passes); }
static void show_real(double x) { if (x != x) puts("nan"); else printf("%.17g\n", x); told(); }
#ifdef LUA
typedef int64_t NUM;
static void show(NUM x) { printf("%lld\n", (long long)x); told(); }
static NUM mod(NUM a, NUM b) { W; W; W; NUM r = a % b; if (r < 0) { W; return r + b; } return r; }
static NUM div_(NUM a, NUM b) { W; W; W; W; W; NUM q = a / b; if (a - q * b < 0) { W; return q - 1; } return q; }
#define MOD(a, b) mod(a, b)
#define DIV(a, b) div_(a, b)
#define BAND(a, b) (W, (a) & (b))
#define BOR(a, b) (W, (a) | (b))
#define XOR(a, b) (W, (a) ^ (b))
#define SHL(a, b) (W, (a) << (b))
#define SHR(a, b) (W, W, (NUM)((uint64_t)(a) >> (b)))
#else
typedef double NUM;
#define show show_real
static int32_t low(double x) { W; W; W; W; W; if (x > -0x1p63 && x < 0x1p63) return (int32_t)(int64_t)x; W; W; x = fmod(x, 0x1p32); return x != x ? 0 : (int32_t)(int64_t)x; }
#define MOD(a, b) (W, fmod(a, b))
#define DIV(a, b) (W, W, floor((double)(a) / (b)))
#define BITS(e) (W, W, W, W, (double)(int32_t)(e))
#define BAND(a, b) BITS(low(a) & low(b))
#define BOR(a, b) BITS(low(a) | low(b))
#define XOR(a, b) BITS(low(a) ^ low(b))
#define SHL(a, b) BITS((uint32_t)low(a) << (b))
#define SHR(a, b) (W, W, W, (double)((uint32_t)low(a) >> (b)))
#endif
