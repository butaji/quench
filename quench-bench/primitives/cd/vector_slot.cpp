#include <cstdio>

struct Array { int values[10]{}; };
struct Vector { Array* storage; };
static Array alloc_array() { return Array{}; }

int main(int argc, char**) {
    const int n = argc > 2 ? 9 : (argc > 1 ? 18000 : 0);
    int total = 0;
    for (int i = 1; i <= n; ++i) {
        Array storage = alloc_array();
        Vector v{&storage};
        v.storage->values[1] = 7;
        total += v.storage->values[1];
    }
    std::printf("%d\n", total);
}
