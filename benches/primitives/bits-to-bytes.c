// Mandelbrot: escape bits shifted into bytes, the bytes summed, row by row of 60 bits. One step: one bit. The bits are made once, before the rounds.
#include <stdio.h>
#include <stdlib.h>

#define SIZE 60
#define BITS (SIZE * SIZE)

static unsigned char escapes[BITS];

int main(int argc, char **argv) {
    long seed = 7;
    for (int i = 0; i < BITS; i++) {
        seed = (seed * 1103 + 12345) % 65536;
        escapes[i] = seed >= 32768;
    }
    long total = 0;
    for (long r = 0, n = atol(argv[1]); r < n; r++) {
        long sum = 0, byte_acc = 0;
        int bit_num = 0, k = 0;
        for (int y = 0; y < SIZE; y++)
            for (int x = 0; x < SIZE; x++) {
                int escape = escapes[k++];
                byte_acc = (byte_acc << 1) + escape;
                bit_num++;
                if (bit_num == 8) {
                    sum += byte_acc;
                    byte_acc = 0;
                    bit_num = 0;
                } else if (x == SIZE - 1) {
                    byte_acc <<= 8 - bit_num;
                    sum += byte_acc;
                    byte_acc = 0;
                    bit_num = 0;
                }
            }
        total += sum;
    }
    printf("%ld\n", total);
}
