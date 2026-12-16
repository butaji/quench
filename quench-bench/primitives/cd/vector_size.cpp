#include <cstdio>

struct Vector {
    int* storage;
    int first_idx;
    int last_idx;
    static Vector make(int size = 0) {
        return {size > 0 ? new int(size) : nullptr, 1, 1};
    }
};

int main(int argc, char**) {
    const int n = argc > 2 ? 9 : (argc > 1 ? 18000 : 0);
    Vector v = Vector::make();
    v.last_idx = n + 1;
    std::printf("%d\n", v.last_idx - v.first_idx);
    delete v.storage;
}
