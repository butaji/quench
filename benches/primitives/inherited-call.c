#include <stdio.h>
#include <stdlib.h>

typedef struct Node Node;
struct Node { long id; Node *link; };

int main(int count, char **args) {
    Node nodes[61];
    for (long i = 0; i < 61; i++) {
        nodes[i].id = i + 1;
        nodes[i].link = &nodes[(i + 17) % 61];
    }
    Node *p = &nodes[0];
    long rounds = atol(args[1]);
    for (long r = 0; r < rounds; r++)
        for (long i = 0; i < 64; i++) p = p->link;
    printf("%ld\n", p->id);
}
