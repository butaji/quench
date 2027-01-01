// Four places inside the set.
#include <stdio.h>
#include <stdlib.h>
#include "small-sets-shared.h"
int main(int c, char **v) {
    static S sets[101];
    long n = 0;
    for (long r = 1, m = atol(v[1]); r <= m; r++)
        for (long i = 1; i <= 100; i++) {
            S *s = sets + i;
            s->n = 0;
            add(s, i); add(s, r); add(s, i); add(s, i + r);
            n += s->n;
        }
    printf("%ld\n", n);
}
