#include <cstdio>

struct Vector {
    struct Storage { int n; };
    Storage child;
    Storage* storage;
    int first_idx;
    int last_idx;
    void advance() { if (!storage) { child = {7}; storage = &child; } last_idx = last_idx + 1; }
    int size() const { return last_idx - first_idx; }
    static Vector make() {
        return {{0}, nullptr, 1, 1};
    }
};

int main(int argc, char**) {
    const int n = argc > 2 ? 9 : (argc > 1 ? 18000 : 0);
    Vector v = Vector::make();
    for (int i = 1; i <= n; ++i) {
        v.advance();
    }
    std::printf("%d\n", (v.storage != nullptr ? v.storage->n : 0) + v.size());
}
