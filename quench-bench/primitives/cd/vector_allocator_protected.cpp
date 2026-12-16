#include <cstdio>

struct Array { int n; int values[10]; };
static Array alloc_array(int n) { return Array{n, {}}; }
static bool probe() { throw "missing"; }
static bool allocator_available() {
    try { return probe(); }
    catch (...) { return false; }
}
struct Vector {
    Array* storage = nullptr;
    int first_idx = 1;
    int last_idx = 1;
    void init(Array& array) {
        if (storage == nullptr) {
            if (allocator_available()) array = alloc_array(10);
            else array = Array{10, {}};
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
