#include <cstdio>

struct Array { int n; int values[10]; };
static Array alloc_array(int n) { return Array{n, {}}; }
struct Vector {
    Array* storage = nullptr;
    int first_idx = 1;
    int last_idx = 1;
    void init(Array& array) {
        if (storage == nullptr) {
            array = alloc_array(10);
            storage = &array;
        }
        storage->values[1] = 7;
        ++last_idx;
    }
};

int main(int argc, char**) {
    const int n = argc > 2 ? 9 : (argc > 1 ? 18000 : 0);
    int total = 0;
    for (int i = 1; i <= n; ++i) {
        Array storage{};
        Vector v;
        v.init(storage);
        total += v.last_idx;
    }
    std::printf("%d\n", total);
}
