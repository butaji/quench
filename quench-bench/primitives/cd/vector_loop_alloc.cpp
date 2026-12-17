#include <cstdio>

struct Storage { int capacity; };
struct Vector { Storage* storage = nullptr; };

void initialize(Vector& v, Storage& child) {
    if (v.storage == nullptr) v.storage = &child;
}

int main(int argc, char**) {
    const int n = argc > 2 ? 9 : (argc > 1 ? 18000 : 0);
    Storage child{7};
    Vector v;
    for (int i = 0; i < n; ++i) initialize(v, child);
    std::printf("%d\n", n > 0 ? v.storage->capacity : 0);
}
