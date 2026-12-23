/* prims.js in C: what each operation costs when the types are known. gcc -O2 -o prims prims.c && ./prims
   Calls go through pointers in memory, because in JavaScript a method can be replaced at any time. */
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#define NI __attribute__((noinline, noclone))
typedef struct P { long v; struct P *next; long k; } P;
static NI long get(P *p) { return p->v; } static NI int inc(int x) { return x + 1; }
static NI int r1(int x) { return x + 1; } static NI int r2(int x) { return x + 2; } static NI int r3(int x) { return x + 3; } static NI int r4(int x) { return x + 4; }
static long (*volatile vget)(P *) = get; static int (*volatile vinc)(int) = inc; static int (*volatile vrun[4])(int) = { r1, r2, r3, r4 };
static char pool[1 << 20];
static NI long f0(long n) { int s = 0; for (long i = 0; i < n; i++) { s += i; __asm__("" : "+r"(s)); } return s; }
static NI long f1(long n) { int s = 1; for (long i = 0; i < n; i++) s = (s << 5 ^ s >> 2) + i; return s; }
static NI long f2(long n) { double x = 0.5; for (long i = 0; i < n; i++) x = x * 0.999 + 0.25; return x * 1000; }
static NI long f3(long n) { P o = { 1 }; volatile P *p = &o; int s = 0; for (long i = 0; i < n; i++) s += p->v; return s; }
static NI long f4(long n) { P o = { 1 }; volatile P *p = &o; for (long i = 0; i < n; i++) p->v = i; return p->v; }
static NI long f5(long n) { static P a[100]; for (int j = 0; j < 100; j++) { a[j].v = j; a[j].next = j ? &a[j - 1] : 0; } P *l = &a[99], *p = l; int s = 0; for (long i = 0; i < n; i++) { p = p->next; if (!p) p = l; s += p->v; } return s; }
static NI long f6(long n) { int s = 0; for (long i = 0; i < n; i++) s = vinc(s); return s; }
static NI long f7(long n) { P o = { 1 }; int s = 0; for (long i = 0; i < n; i++) s += vget(&o); return s; }
static NI long f8(long n) { int s = 0; for (long i = 0; i < n; i++) s = vrun[i & 3](s); return s; }
static NI long f10(long n) { size_t at = 0; P *volatile p = 0; for (long i = 0; i < n; i++) { if (at + sizeof(P) > sizeof pool) at = 0; P *q = (P *)(pool + at); at += sizeof(P); q->v = i; q->next = 0; q->k = 1; p = q; } return p->v; }
static NI long f11(long n) { static long a[256]; for (int j = 0; j < 256; j++) a[j] = j; int s = 0; for (long i = 0; i < n; i++) { s += a[i & 255]; __asm__("" : "+r"(s)); } return s; }
static NI long f12(long n) { static volatile long a[256]; for (long i = 0; i < n; i++) a[i & 255] = i; return a[7]; }
static NI long f13(long n) { static double a[258]; double l = 0.5; for (int j = 0; j < 258; j++) a[j] = j * .5; for (long i = 0; i < n; i++) { int k = i & 255; l = a[k] = (l + a[k + 1]) * 0.25; } return l * 1000; }
static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec * 1e9 + t.tv_nsec; }
int main(void) {
  struct { const char *name; long (*f)(long); } p[] = { {"loop", f0}, {"bits", f1}, {"float", f2}, {"field get", f3}, {"field set", f4}, {"list walk", f5}, {"call global", f6}, {"call method", f7}, {"call 4 shapes", f8}, {"call closure", f6}, {"new object", f10}, {"array get", f11}, {"array set", f12}, {"float stencil", f13} };
  volatile long sink = 0;
  for (size_t q = 0; q < sizeof p / sizeof *p; q++) { long n = 20000000; double best = 1e18; for (int r = 0; r < 5; r++) { double s = now(); sink += p[q].f(n); double t = (now() - s) / n; if (t < best) best = t; } printf("%s\t%.2f\n", p[q].name, best); }
}
