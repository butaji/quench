#include <stdio.h>
#include <stdlib.h>

typedef struct { unsigned scale, offset, value; } Link;

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    unsigned rounds = atoi(argv[1]), sum = 0;
    Link links[64];
    for (int i = 0; i < 64; ++i) links[i] = (Link){i % 5 + 1, i + 3, 0};
    for (unsigned r = 0; r < rounds; ++r) {
        unsigned x = sum % 4096;
        for (int i = 0; i < 64; ++i) {
            Link *p = &links[i];
            p->value = (p->scale * x + p->offset) % 4096;
            x = p->value;
        }
        sum += links[r % 64].value;
    }
    printf("%u\n", sum);
}
