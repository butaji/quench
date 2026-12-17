#include <cstdio>

struct Vector {
    struct Storage { int n; } storage;
};

static int get(const Vector& v) {
    return v.storage.n;
}

int main(int argc, char**) {
    const Vector v{{argc > 1 ? 11 : 10}};
    int result = 0;
    for (int i = 1; i <= 4; ++i) result = get(v);
    std::printf("%d\n", result);
}
