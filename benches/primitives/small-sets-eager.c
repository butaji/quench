// Best compact C control for the two-phase eager small-set probe.
#include <stdio.h>
#include <stdlib.h>
#include "small-sets-shared.h"
int main(int c, char **v) {
    static S sets[100];
    long total = 0;
    for (long r = 1, m = atol(v[1]); r <= m; r++) {
        for (int i = 0; i < 100; i++) sets[i].n = 0;
        for (int i = 1; i <= 100; i++) {
            S *s = sets + i - 1;
            add(s, i); add(s, r); add(s, i); add(s, i + r);
            total += s->n;
        }
    }
    printf("%ld\n", total);
}
