#include <cstdio>

struct Defaults { int first_idx = 79; };
struct Vector : Defaults {
    int* storage = nullptr;
    int first_idx = 1;
    int last_idx = 1;
    void step() { last_idx = last_idx + 1; }
};

int main(int argc, char**) {
    const int n = argc > 2 ? 9 : (argc > 1 ? 18000 : 0);
    int total = 0;
    for (int i = 1; i <= n; ++i) {
        Vector v;
        v.step();
        total += v.last_idx;
    }
    std::printf("%d\n", total);
}
