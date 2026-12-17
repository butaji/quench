#include <cstdio>

struct Storage { int n; };
struct Vector { Storage* storage = nullptr; };

int main(int argc, char**) {
    const int n = argc > 2 ? 9 : (argc > 1 ? 18000 : 0);
    Storage child{10};
    Vector v;
    if (v.storage == nullptr) v.storage = &child;
    std::printf("%d\n", v.storage->n + n);
}
