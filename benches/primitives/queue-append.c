// The queue knows its last packet.
#include <stdio.h>
#include <stdlib.h>
typedef struct P { struct P *link; long datum; } P;
int main(int c, char **v) {
    P all[4], *a = all, *b = 0, *end = 0;
    for (int i = 0; i < 4; i++) all[i] = (P){i < 3 ? all + i + 1 : 0, i + 1};
    long sum = 0;
    for (long r = atol(v[1]); r > 0; r--)
        for (long i = 1; i <= 64; i++) {
            P *p = a;
            a = p->link;
            p->link = 0;
            if (b) end->link = p; else b = p;
            end = p;
            sum += p->datum * i % 5;
            if (!a) { a = b; b = 0; }
        }
    printf("%ld\n", sum);
}
