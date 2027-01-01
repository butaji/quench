#ifndef QUENCH_SMALL_SETS_SHARED_H
#define QUENCH_SMALL_SETS_SHARED_H
typedef struct { long n, item[10]; } S;
static inline void add(S *s, long x) {
    for (long i = 0; i < s->n; i++) if (s->item[i] == x) return;
    s->item[s->n++] = x;
}
#endif
