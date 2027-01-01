#include <stdio.h>
#include <stdlib.h>

typedef struct {
    unsigned char free_rows[8];
    unsigned char free_maxs[16];
    unsigned char free_mins[16];
    long queen_rows[8];
} Board;

static int get_row_column(Board *self, long r, long c) {
    return self->free_rows[r] && self->free_maxs[c + r] && self->free_mins[c - r + 7];
}

static void set_row_column(Board *self, long r, long c, unsigned char value) {
    self->free_rows[r] = value;
    self->free_maxs[c + r] = value;
    self->free_mins[c - r + 7] = value;
}

static int place_queen(Board *self, long c) {
    for (long r = 0; r < 8; r++) {
        if (get_row_column(self, r, c)) {
            self->queen_rows[r] = c + 1;
            set_row_column(self, r, c, 0);
            if (c == 7) return 1;
            if (place_queen(self, c + 1)) return 1;
            set_row_column(self, r, c, 1);
        }
    }
    return 0;
}

static int queens(Board *self) {
    for (long r = 0; r < 8; r++) {
        self->free_rows[r] = 1;
        self->queen_rows[r] = -1;
    }
    for (long i = 0; i < 16; i++) self->free_maxs[i] = self->free_mins[i] = 1;
    return place_queen(self, 0);
}

int main(int count, char **args) {
    Board board;
    long rounds = atol(args[1]), sum = 0;
    for (long i = 0; i < rounds; i++) {
        if (queens(&board))
            for (long r = 0; r < 8; r++) sum += (r + 1) * board.queen_rows[r];
    }
    printf("%ld\n", sum);
}
