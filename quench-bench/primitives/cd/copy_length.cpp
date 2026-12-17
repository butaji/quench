#include <cstdio>

struct Cell { int n; int slots[10]; };

int main(int argc, char**) {
    const int n = argc > 1 ? 5 : 3;
    Cell first{n, {}};
    Cell* a = &first;
    for (int i = 1; i <= n; ++i) a->slots[i] = i;
    Cell second{2 * a->n, {}};
    Cell* b = &second;
    for (int i = 1; i <= a->n; ++i) b->slots[i] = a->slots[i];
    a = b;
    std::printf("%d\n", a->slots[n]);
}
