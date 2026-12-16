#include <cstdio>

struct Array { int n = 10; int values[11]{}; };
struct Vector {
    Array* storage;
    int last_idx;
    void push(int x) {
        if (storage == nullptr) return;
        if (last_idx > storage->n) return;
        storage->values[last_idx] = x;
        last_idx = last_idx + 1;
    }
};
static Array alloc_array() { return Array{}; }

int main(int argc, char**) {
    const int n = argc > 2 ? 9 : (argc > 1 ? 18000 : 0);
    int total = 0;
    for (int i = 1; i <= n; ++i) {
        Array storage = alloc_array();
        Vector v{&storage, 1};
        v.push(7);
        total += v.storage->values[1] + v.last_idx;
    }
    std::printf("%d\n", total);
}
