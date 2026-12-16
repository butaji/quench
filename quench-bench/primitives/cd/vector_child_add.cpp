#include <cstdio>

static int base() { return 5; }
static int create() { return base() + 2; }
struct Array { int n = 10; int values[11]{}; };
struct Vector {
    Array* storage = nullptr;
    int first_idx = 1;
    int last_idx = 1;
    void init(Array& array) {
        if (storage == nullptr) {
            array = Array{};
            storage = &array;
        } else {
            int j = 0;
            while (j < 1) j = j + 1;
            return;
        }
        storage->values[last_idx] = create();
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
        total += (v.last_idx + v.storage->values[1]);
    }
    std::printf("%d\n", total);
}
