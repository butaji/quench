#include <cstdio>

struct Array { int n; };
struct Vector {
    Array* storage = nullptr;
    int first_idx = 1;
    int last_idx = 1;
    void init(Array& array) {
        if (storage == nullptr) {
            array = Array{10};
            storage = &array;
        }
        last_idx = last_idx + 1;
    }
};

int main(int argc, char**) {
    const int n = argc > 2 ? 9 : (argc > 1 ? 18000 : 0);
    int total = 0;
    for (int i = 1; i <= n; ++i) {
        Array storage{};
        Vector v;
        v.init(storage);
        total += (v.last_idx + v.storage->n);
    }
    std::printf("%d\n", total);
}
