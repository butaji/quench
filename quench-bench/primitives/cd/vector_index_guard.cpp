#include <cstdio>

struct Vector {
    unsigned char storage[18001];
    int first_idx;
    int last_idx;
    void advance(int elem) { if (last_idx > 18000) return; storage[last_idx] = elem; last_idx = last_idx + 1; }
    int size() const { return last_idx - first_idx; }
    static Vector make() {
        return {{}, 1, 1};
    }
};

int main(int argc, char**) {
    const int n = argc > 2 ? 9 : (argc > 1 ? 18000 : 0);
    Vector v = Vector::make();
    for (int i = 1; i <= n; ++i) {
        v.advance(i);
    }
    std::printf("%d\n", v.storage[n]);
}
