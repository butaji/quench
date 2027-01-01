// Room for all of them stands on the stack.
#include <stdio.h>
#include <stdlib.h>
typedef struct N { long number; struct N *next, *other; } N;
int main(int c, char **v) {
    static N node[65];
    for (long i = 1; i <= 63; i++) node[i] = (N){i, i < 32 ? node + 2 * i : 0, i < 32 ? node + 2 * i + 1 : 0};
    long sum = 0;
    for (long r = atol(v[1]); r > 0; r--) {
        N *todo[64], **first = todo, **last = todo;
        *last++ = node + 1;
        while (first != last) {
            N *n = *first++;
            sum += n->number;
            if (n->next) { *last++ = n->next; *last++ = n->other; }
        }
        __asm__ volatile("" : : "r"(todo) : "memory");
    }
    printf("%ld\n", sum);
}
