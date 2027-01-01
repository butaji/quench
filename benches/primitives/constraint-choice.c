// Strengths and the direction are numbers inside the records.
#include <stdio.h>
#include <stdlib.h>
typedef struct { long mark; int walk; } V;
typedef struct { V *v1, *v2; int strength, direction; } B;
int main(int c, char **v) {
    static V var[65];
    static B all[65];
    var[0] = (V){0, 1};
    for (int i = 1; i <= 64; i++) {
        var[i] = (V){0, i * 5 % 7 + 1};
        all[i] = (B){var + i - 1, var + i, i * 3 % 7 + 1, 0};
    }
    long n = 0;
    for (long r = 1, m = atol(v[1]); r <= m; r++)
        for (int i = 1; i <= 64; i++) {
            B *b = all + i;
            V *p = b->v1, *q = b->v2;
            int s = b->strength, d;
            if (p->mark == r) d = q->mark != r && s < q->walk ? 1 : 0;
            else if (q->mark == r) d = s < p->walk ? 2 : 0;
            else if (p->walk > q->walk) d = s < p->walk ? 2 : 0;
            else d = s < q->walk ? 1 : 2;
            b->direction = d;
            if (d) {
                (d == 1 ? q : p)->mark = r;
                int w = (d == 1 ? p : q)->walk;
                n += w > s ? w : s;
            }
        }
    printf("%ld\n", n);
}
