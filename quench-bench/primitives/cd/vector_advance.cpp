#include <cstdio>

struct Array { int values[10]{}; };
struct Vector { Array* storage; int last_idx; };
static Array alloc_array() { return Array{}; }

int main(int argc, char**) {
    const int n = argc > 2 ? 9 : (argc > 1 ? 18000 : 0);
    int total = 0;
    for (int i = 1; i <= n; ++i) {
        Array storage = alloc_array();
        Vector v{&storage, 1};
        v.storage->values[v.last_idx] = 7;
        v.last_idx = v.last_idx + 1;
        total += v.storage->values[1] + v.last_idx;
    }
    std::printf("%d\n", total);
}
