#include <cstdio>

struct Vector {
    int* storage;
    int first_idx;
    int last_idx;
    int size() const { return last_idx - first_idx; }
    static Vector make(int size = 0) {
        return {size > 0 ? new int(size) : nullptr, 1, 1};
    }
};

int main(int argc, char**) {
    const int n = argc > 2 ? 9 : (argc > 1 ? 18000 : 0);
    Vector v = Vector::make();
    for (int i = 1; i <= n; ++i) {
        v.last_idx = v.last_idx + 1;
    }
    std::printf("%d\n", v.size());
    delete v.storage;
}
