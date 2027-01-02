// A block knows its own number, and edges stand one behind another.
#include <stdio.h>
#include <stdlib.h>
typedef struct { int number; } B;
int main(int c, char **v) {
    static B block[501];
    static int last[501], start[502];
    static B *edge[1001];
    int k = 0;
    for (int i = 1; i <= 500; i++) { block[i].number = i; last[i] = i + i % 9; }
    for (int i = 1; i <= 500; i++) {
        start[i] = k;
        edge[k++] = block + i * 7 % 500 + 1;
        if (i % 2 == 0) edge[k++] = block + (i + 3 < 500 ? i + 3 : 500);
    }
    start[501] = k;
    long back = 0, forth = 0;
    for (long r = atol(v[1]); r > 0; r--)
        for (int w = 1; w <= 500; w++)
            for (int e = start[w]; e < start[w + 1]; e++) {
                int n = edge[e]->number;
                if (w <= n && n <= last[w]) back++; else forth += n;
            }
    printf("%ld\n", forth * 2 + back);
}
