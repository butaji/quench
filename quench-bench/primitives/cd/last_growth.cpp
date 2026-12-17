#include <cstdio>

struct Vector {
    struct Storage { int n; int values[22]; } storage;
    int last_idx;
    void advance() {
        if (last_idx > storage.n) storage = {2 * storage.n, {}};
        storage.values[last_idx] = last_idx;
        last_idx = last_idx + 1;
    }
    static Vector make() { return {{10, {}}, 1}; }
};

int main(int argc, char**) {
    const int n = argc > 1 ? 21 : 11;
    Vector v = Vector::make();
    for (int i = 1; i <= n; ++i) v.advance();
    std::printf("%d\n", v.storage.values[n]);
}
