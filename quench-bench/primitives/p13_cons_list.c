// OPS_PER_ITER=998400
// C analogue of p13_cons_list.js: malloc'd cons cells and the same recursive helpers, NOINL on every
// function the JS primitive calls. Every cell a runIter allocates is freed before it returns.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

struct pair { int32_t car; struct pair *cdr; };
typedef int32_t (*Proc)(int32_t);

static struct pair *NOINL sc_cons(int32_t car, struct pair *cdr) {
  struct pair *p = malloc(sizeof *p);
  if (p == NULL) abort();
  p->car = car;
  p->cdr = cdr;
  return p;
}
static struct pair *NOINL sc_build_range(int32_t n, int32_t init) {
  struct pair *res = NULL;
  for (int32_t i = 0; i < n; i++) res = sc_cons(i + init, res);
  return res;
}
static int32_t NOINL sc_length_rec(const struct pair *l) {
  return l == NULL ? 0 : 1 + sc_length_rec(l->cdr);
}
static struct pair *NOINL sc_reverse_rec(struct pair *l, struct pair *acc) {
  return l == NULL ? acc : sc_reverse_rec(l->cdr, sc_cons(l->car, acc));
}
static struct pair *NOINL sc_append_rec(struct pair *l1, struct pair *l2) {
  return l1 == NULL ? l2 : sc_cons(l1->car, sc_append_rec(l1->cdr, l2));
}
static struct pair *NOINL sc_map_rec(Proc proc, struct pair *l) {
  return l == NULL ? NULL : sc_cons(proc(l->car), sc_map_rec(proc, l->cdr));
}
static int32_t NOINL sc_checksum_rec(const struct pair *l, int32_t h) {
  return l == NULL ? h : sc_checksum_rec(l->cdr, (int32_t)((uint32_t)h * 31u + (uint32_t)l->car));
}
static int32_t NOINL sc_salt(int32_t x) {
  return (int32_t)((uint32_t)x * 3u + 1u);
}

static void free_list(struct pair *l) {
  while (l != NULL) {
    struct pair *n = l->cdr;
    free(l);
    l = n;
  }
}
static void free_prefix(struct pair *l, int32_t k) {
  for (; k > 0; k--) {
    struct pair *n = l->cdr;
    free(l);
    l = n;
  }
}

static int32_t run_iter(void) {
  uint32_t acc = 0;
  for (int32_t r = 0; r < 600; r++) {
    BODY_BARRIER();
    struct pair *l = sc_build_range(128, r);
    struct pair *rev = sc_reverse_rec(l, NULL);
    struct pair *app = sc_append_rec(l, rev);
    struct pair *mapped = sc_map_rec(sc_salt, app);
    ESCAPE(mapped);
    acc += (uint32_t)sc_checksum_rec(mapped, sc_length_rec(mapped));
    free_list(l);
    free_list(rev);
    free_prefix(app, 128);
    free_list(mapped);
  }
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p13_cons_list %d\n", (int32_t)sum);
  return 0;
}
