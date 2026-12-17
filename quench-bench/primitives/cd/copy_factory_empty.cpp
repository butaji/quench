#include <cstdio>

struct Cell { int n; int slots[10]; };
struct Owner { Cell* storage; int last; };
static Cell alloc(int n) { return Cell{n, {}}; }

int main(int argc, char**) {
    const int n = argc > 1 ? 5 : 3;
    Cell first{n, {}};
    Cell* a = &first;
    for (int i = 1; i <= n; ++i) a->slots[i] = i;
    Owner v{a, n + 1};
    Cell second{};
    if (v.storage == nullptr) {
        second = alloc(10);
        v.storage = &second;
    } else if (v.last > v.storage->n) {
        second = alloc(2 * v.storage->n);
        Cell* b = &second;
        for (int i = 1; i <= v.storage->n; ++i) b->slots[i] = v.storage->slots[i];
        v.storage = b;
    }
    v.storage->slots[v.last] = 17;
    v.last=v.last+1;
    std::printf("%d\n", v.last);
}
