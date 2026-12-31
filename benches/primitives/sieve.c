#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    int rounds = atoi(argv[1]), sum = 0;
    for (int r = 0; r < rounds; ++r) {
        unsigned char flags[5001];
        int end = 5000 - r % 64;
        for (int i = 2; i <= end; ++i) flags[i] = 1;
        for (int i = 2; i <= end; ++i) {
            if (!flags[i]) continue;
            ++sum;
            for (int k = i + i; k <= end; k += i) flags[k] = 0;
        }
    }
    printf("%d\n", sum);
}
