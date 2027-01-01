// Set and restore a queen's three occupancy fields, then check a moving slot.
#include <stdio.h>
#include <stdlib.h>

typedef struct { unsigned char rows[9], maxs[17], mins[17]; } Board;
static const int row_for[8] = {1, 5, 8, 6, 3, 7, 2, 4};

static void set_row_column(Board *b, int r, int c, unsigned char value) {
    b->rows[r] = value;
    b->maxs[c + r] = value;
    b->mins[c - r + 8] = value;
}

int main(int argc, char **argv) {
    Board board = {0};
    for (int i = 1; i <= 8; i++) board.rows[i] = 1;
    for (int i = 1; i <= 16; i++) board.maxs[i] = board.mins[i] = 1;
    long sum = 0;
    for (long round = 1, n = atol(argv[1]); round <= n; round++) {
        for (int c = 1; c <= 8; c++) set_row_column(&board, row_for[c - 1], c, 0);
        __asm__ volatile("" : : "r"(&board) : "memory");
        int k = (int)((round - 1) % 8), r = row_for[k];
        sum += !board.rows[r] + !board.maxs[k + 1 + r] + !board.mins[k + 1 - r + 8];
        for (int c = 1; c <= 8; c++) set_row_column(&board, row_for[c - 1], c, 1);
        __asm__ volatile("" : : "r"(&board) : "memory");
        sum += board.rows[r] + board.maxs[k + 1 + r] + board.mins[k + 1 - r + 8];
    }
    printf("%ld\n", sum);
}
