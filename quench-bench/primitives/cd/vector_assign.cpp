#include <cstdio>

struct Array { int n; };
static Array alloc_array(int n) { return Array{n}; }
struct Vector {
    Array storage{};
    int first_idx = 1;
    int last_idx = 1;
};

int main(int argc, char**) {
    const int n = argc > 2 ? 9 : (argc > 1 ? 18000 : 0);
    int total = 0;
    for (int i = 1; i <= n; ++i) {
        Vector v;
        v.storage = alloc_array(10);
        total += v.storage.n;
    }
    std::printf("%d\n", total);
}
