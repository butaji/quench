#include <cstdio>

struct Storage { int n; };
struct Vector { int last; Storage storage; };

static void append(Vector& v, int i) {
    if (i > v.storage.n) v.storage = Storage{2 * v.storage.n};
}

int main(int argc, char**) {
    Vector v{1, Storage{argc > 1 ? 6 : 10}};
    for (int i = 1; i <= 21; ++i) append(v, i);
    std::printf("%d\n", v.storage.n);
}
