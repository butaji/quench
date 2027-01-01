// Flags are bits of one word, so one masked table of eight answers says it.
#include <stdio.h>
#include <stdlib.h>
typedef struct T { struct T *link; long identity; unsigned char flags; } T;   // 1 pending, 2 waiting, 4 holding
int main(int c, char **v) {
    T *list = 0;
    for (long i = 1; i <= 64; i++) { T *t = malloc(sizeof *t); *t = (T){list, i, (i % 3 == 0) | (i % 2 == 0) << 1 | (i % 5 == 0) << 2}; list = t; }
    long runs = 0;
    for (long r = atol(v[1]); r > 0; r--)
        for (T *t = list; t; t = t->link)
            if (0x0b >> t->flags & 1) { runs += t->identity; t->flags ^= 2; }
    printf("%ld\n", runs);
}
