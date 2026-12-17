#include <cstdio>

struct Storage { int n; };
struct Owner { Storage* storage; int last; };

static int add(const Owner& v, int elem) {
    return v.storage->n;
}

int main(int argc, char**) {
    const int n = argc > 1 ? 5 : 3;
    Storage a{n};
    Owner v{&a, n + 1};
    std::printf("%d\n", add(v, 17));
}
