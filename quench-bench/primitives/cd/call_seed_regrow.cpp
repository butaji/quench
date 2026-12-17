#include <cstdio>

struct Record { int x; };
struct Storage { int n; const Record* elements[11]; };
struct Ops;
struct Owner { Storage* storage; int first_idx; int last_idx; const Ops* parent; };
using Add = void (*)(Owner&, const Record*, Storage&, Storage&);
using At = const Record* (*)(const Owner&, int);
struct Ops { Add add; At at; };

static void add(Owner& v, const Record* elem, Storage& replacement1, Storage& replacement2) {
    if (v.storage == nullptr) {
        replacement1 = Storage{};
        replacement1.n = 10;
        v.storage = &replacement1;
    } else if (v.last_idx > v.storage->n) {
        const int capacity = v.storage->n;
        Storage& replacement = v.storage == &replacement1 ? replacement2 : replacement1;
        replacement = Storage{};
        replacement.n = 2 * capacity;
        for (int i = 1; i <= capacity; ++i) {
            replacement.elements[i] = v.storage->elements[i];
        }
        v.storage = &replacement;
    }
    v.storage->elements[v.last_idx] = elem;
    v.last_idx = v.last_idx + 1;
}
static const Record* at(const Owner& v, int index) {
    if (v.storage == nullptr) return nullptr;
    if (index > v.storage->n) return nullptr;
    return v.storage->elements[index];
}

static Storage& alloc(Storage& storage, int capacity) {
    storage = Storage{};
    storage.n = capacity;
    return storage;
}

static Owner owner(Storage& storage, int capacity, const Ops* parent) {
    return Owner{&alloc(storage, capacity), 1, 1, parent};
}

int main(int argc, char**) {
    const int n = argc > 1 ? 5 : 3;
    Storage a{};
    Storage replacement1{};
    Storage replacement2{};
    const Record first{n + 17};
    const Record second{n + 19};
    const Record third{n + 21};
    const Ops ops{add, at};
    Owner v = owner(a, 1, &ops);
    ops.add(v, &first, replacement1, replacement2);
    ops.add(v, &second, replacement1, replacement2);
    ops.add(v, &third, replacement1, replacement2);
    std::printf("%d\n", v.storage->elements[2]->x);
}
