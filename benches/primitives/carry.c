#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    int rounds = atoi(argv[1]);
    uint16_t digits[64];
    for (int i = 0; i < 64; ++i) digits[i] = i * 17 + 1;
    unsigned sum = 0;
    for (int r = 0; r < rounds; ++r) {
        unsigned carry = r & 255;
        for (int i = 0; i < 64; ++i) {
            unsigned x = digits[i] * 257u + carry;
            digits[i] = (uint16_t)x;
            carry = x >> 16;
        }
        sum += digits[r & 63] + carry;
    }
    printf("%u\n", sum);
}
