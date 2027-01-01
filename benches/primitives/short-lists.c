// Two elements have their place in the object itself, and the object that is let go is used again.
#include <stdio.h>
#include <stdlib.h>
typedef struct { long value, mark; long n, item[2]; } V;
int main(int c, char **v) {
    static V kept[201];
    long sum = 0;
    for (long r = 1, m = atol(v[1]); r <= m; r++)
        for (long i = 1; i <= 200; i++) {
            V *p = kept + i;
            for (long k = 0; k < p->n; k++) sum += p->item[k];
            *p = (V){i, 0, 1 + (i % 2 == 0), {i, r}};
        }
    printf("%ld\n", sum);
}
