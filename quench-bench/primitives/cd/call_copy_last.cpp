#include <cstdio>

struct Record { int x; };
struct Storage { int n; const Record* elements[11]; };
struct Owner { Storage* storage; int last; };

static void alloc(Storage& target, int n) {
    target = Storage{};
    target.n = n;
}

static void add(Owner& v, const Record* elem, Storage& replacement) {
    if (v.storage == nullptr) {
        alloc(replacement, 10);
        v.storage = &replacement;
    } else if (v.last > v.storage->n) {
        alloc(replacement, 2 * v.storage->n);
        for (int i = 1; i <= v.storage->n; ++i) {
            replacement.elements[i] = v.storage->elements[i];
        }
        v.storage = &replacement;
    }
    v.storage->elements[v.last] = elem;
    v.last = v.last + 1;
    return;
}

int main(int argc, char**) {
    const int n = argc > 1 ? 5 : 3;
    Storage a;
    alloc(a, n);
    Storage replacement{};
    const Record first{n + 17};
    const Record second{n + 19};
    Owner v{&a, n + 1};
    add(v, &first, replacement);
    add(v, &second, replacement);
    std::printf("%d\n", v.storage->elements[v.last - 1]->x);
}
