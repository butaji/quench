#include <cstdio>

struct Storage { int n; };
struct Vector { int last; Storage storage; };

static Storage alloc(int n) { return {n}; }

static int grow(const Vector& v) {
    if (v.storage.n < v.last) return alloc(2 * v.storage.n).n;
    return 24;
}

int main(int argc, char**) {
    const int n = argc > 1 ? 13 : 1073741824;
    std::printf("%d\n", grow({14, {n}}));
}
