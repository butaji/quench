#include <stdio.h>
#include <stdlib.h>

struct node {
    unsigned long value;
    struct node *next;
};

int main(int argc, char **argv) {
    if (argc != 2) return 1;
    long rounds = strtol(argv[1], NULL, 10);
    struct node nodes[32], *heads[3] = {NULL};
    for (long i = 0; i < 32; ++i) {
        nodes[i] = (struct node){i + 1, heads[0]};
        heads[0] = &nodes[i];
    }

    // One transfer pops a live node and pushes it onto a different stack.
    unsigned long sum = 0;
    for (long i = 0; i < rounds; ++i) {
        unsigned long from = sum % 3;
        while (!heads[from]) from = (from + 1) % 3;
        struct node *node = heads[from];
        heads[from] = node->next;
        unsigned long to = (from + 1 + node->value % 2) % 3;
        node->next = heads[to];
        heads[to] = node;
        node->value = (node->value + 1) % 256;
        sum = (sum * 33 + node->value) % 1073741824;
    }
    printf("%lu\n", sum);
    return 0;
}
