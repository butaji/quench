// Ask every candidate square on eight boards with successive queen prefixes.
#include <stdio.h>
#include <stdlib.h>

typedef struct { unsigned char rows[9], maxs[17], mins[17]; } Board;
static const int row_for[8] = {1, 5, 8, 6, 3, 7, 2, 4};

int main(int argc, char **argv) {
    static Board boards[8];
    for (int c = 0; c < 8; c++) {
        Board *b = boards + c;
        for (int i = 1; i <= 8; i++) b->rows[i] = 1;
        for (int i = 1; i <= 16; i++) b->maxs[i] = b->mins[i] = 1;
        for (int j = 0; j < c; j++) {
            int r = row_for[j], col = j + 1;
            b->rows[r] = 0;
            b->maxs[col + r] = 0;
            b->mins[col - r + 8] = 0;
        }
    }
    long sum = 0;
    for (long round = atol(argv[1]); round > 0; round--) {
        for (int c = 1; c <= 8; c++) {
            Board *b = boards + c - 1;
            for (int r = 1; r <= 8; r++)
                if (b->rows[r] && b->maxs[c + r] && b->mins[c - r + 8]) sum += r;
        }
        __asm__ volatile("" : : "r"(boards) : "memory");
    }
    printf("%ld\n", sum);
}
