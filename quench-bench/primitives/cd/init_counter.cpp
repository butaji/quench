#include <cstdio>
#include <optional>

struct Storage { int n; };
static Storage alloc(int n) { return {n}; }

struct Vector {
    std::optional<Storage> storage;
    int first = 1, last = 1;
    void advance(int) {
        if (!storage) storage = alloc(10);
        ++last;
    }
    int size() const { return last - first; }
};

int main(int argc, char**) {
    const int n = argc > 2 ? 9 : (argc > 1 ? 18000 : 0);
    Vector v;
    for (int i = 1; i <= n; ++i) v.advance(i);
    std::printf("%d\n", v.size());
}
