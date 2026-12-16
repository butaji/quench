#include <cstdio>
#include <cstdlib>

struct Array { int n; int values[10]; };
static constexpr bool allocator_enabled = false;
static Array alloc_array(int n) {
    if constexpr (allocator_enabled) std::abort();
    return Array{n, {}};
}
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
    Array storage{};
    Vector v;
    v.init(storage);
    std::printf("%d\n", v.first_idx + n);
}
