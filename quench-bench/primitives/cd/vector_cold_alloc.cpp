#include <cstdio>

struct Vector {
    struct Storage { unsigned char data[18001]; int n; };
    Storage* storage;
    int first_idx;
    int last_idx;
    void advance(int elem) { if (!storage) storage = new Storage{{}, 18000}; if (last_idx > storage->n) return; storage->data[last_idx] = elem; last_idx = last_idx + 1; }
    int size() const { return last_idx - first_idx; }
    static Vector make(Storage* storage) {
        return {storage, 1, 1};
    }
};

int main(int argc, char**) {
    const int n = argc > 2 ? 9 : (argc > 1 ? 18000 : 0);
    Vector::Storage storage{{}, 18000};
    Vector v = Vector::make(&storage);
    for (int i = 1; i <= n; ++i) {
        v.advance(i);
    }
    std::printf("%d\n", v.storage->data[n]);
    if (v.storage != &storage) delete v.storage;
}
