// Havlak: a walk in depth first order over a graph of 1,000 nodes, numbering them. Recursive, out edges in short lists. One step: one node numbered.
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>

#define N 1000
#define UNVISITED INT_MAX

typedef struct {
    int number, last, n_out, out[3];
} Node;

static Node nodes[N + 1];
static long total;

static int dfs(int node, int current) {
    Node *n = &nodes[node];
    n->number = current;
    int last = current;
    for (int i = 0; i < n->n_out; i++) {
        int target = n->out[i];
        if (nodes[target].number == UNVISITED) last = dfs(target, last + 1);
    }
    n->last = last;
    total += (long)current * last;
    return last;
}

int main(int argc, char **argv) {
    for (int i = 1; i <= N; i++) {
        Node *n = &nodes[i];
        n->out[n->n_out++] = (i * 7) % N + 1;
        if (i % 3 == 0) n->out[n->n_out++] = (i * 13) % N + 1;
        if (i < N) n->out[n->n_out++] = i + 1;
    }
    for (long r = 0, rounds = atol(argv[1]); r < rounds; r++) {
        for (int i = 1; i <= N; i++) nodes[i].number = UNVISITED;
        dfs(1, 1);
    }
    printf("%ld\n", total);
}
