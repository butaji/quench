#include <cstdio>

struct Key { int value; };
struct Entry { const Key* key; };

static Entry make(const Key* key) { return {key}; }

static int run(bool present) {
    const Key child{present ? 26 : 33};
    const Entry entry = make(present ? &child : nullptr);
    return entry.key == &child ? child.value : 24;
}

int main(int argc, char**) {
    std::printf("%d\n", run(argc > 1));
}
