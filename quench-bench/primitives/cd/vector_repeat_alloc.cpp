#include <cstdio>

struct Storage { int n; };
struct Vector { Storage* storage = nullptr; };

void initialize(Vector& v, Storage& child) {
    if (v.storage == nullptr) v.storage = &child;
}

int main(int argc, char**) {
    const int n = argc > 2 ? 9 : (argc > 1 ? 18000 : 0);
    Storage child{10};
    Vector v;
    initialize(v, child);
    initialize(v, child);
    std::printf("%d\n", v.storage->n + n);
}
