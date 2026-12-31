#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    const char text[] = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaabaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaac";
    const char needle[] = "aaaaaaaaaaaaaaab";
    const int last = sizeof(needle) - 2;
    int rounds = atoi(argv[1]), sum = 0;
    for (int r = 0; r < rounds; ++r) {
        const char *end = text + sizeof(text) - 1;
        const char *q = text + r % 96 + last;
        while ((q = memchr(q, needle[last], end - q))) {
            if (!memcmp(q - last, needle, last)) {
                sum += (int)(q - last - text) + 1;
                break;
            }
            ++q;
        }
    }
    printf("%d\n", sum);
}
