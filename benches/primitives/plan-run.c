// The plan as an array of records with their kind and the four places they use.
#include <stdio.h>
#include <stdlib.h>
#include <math.h>
typedef struct { double *to, *from, *scale, *offset; int kind; } C;
int main(int c, char **v) {
    static double value[101], three = 3, one = 1, unit = 1;
    static C plan[200];
    int n = 0;
    double *first = value, *last = value;
    *first = 3;
    for (long i = 1; i <= 100; i++) {
        double *next = value + i;
        *next = i;
        if (i % 6 == 0) {
            plan[n++] = (C){next, last, &unit, &one, 2};
            plan[n++] = (C){next, last, &three, &one, 1};
        } else plan[n++] = (C){next, last, 0, 0, 0};
        last = i % 20 == 0 ? first : next;
    }
    double sum = 0;
    for (long r = 1, m = atol(v[1]); r <= m; r++) {
        *first = r % 7;
        for (int i = 0; i < n; i++) {
            C *p = plan + i;
            if (!p->kind) *p->to = *p->from;
            else if (p->kind == 1) *p->to = *p->from * *p->scale + *p->offset;
            else *p->to = (*p->from - *p->offset) / *p->scale;
        }
        sum += fmod(*last, 1000);
    }
    printf("%.0f\n", sum);
}
