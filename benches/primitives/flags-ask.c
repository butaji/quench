// A byte each, eight asked at once: the lowest byte that is set is the next flag.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int main(int c, char **v) {
    static unsigned char flags[5008];
    memset(flags, 1, 5000);
    for (int i = 2; i <= 70; i++)
        for (int k = i + i; k <= 5000; k += i) flags[k - 1] = 0;
    long sum = 0;
    for (long r = 1, m = atol(v[1]); r <= m; r++) {
        flags[r % 5000] = r % 3 == 0;
        for (long i = 1; i <= 5000; i += 8) {
            unsigned long eight;
            memcpy(&eight, flags + i - 1, 8);
            for (; eight; eight &= eight - 1) sum += i + (__builtin_ctzl(eight) >> 3);
        }
    }
    printf("%ld\n", sum);
}
