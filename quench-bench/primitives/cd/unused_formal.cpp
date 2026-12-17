#include <cstdio>

struct Exports { void (*create)(); };
struct Module { Exports exports; };

static void initialize(Module&, Exports& exports) {
    exports.create = [] {};
}

int main(int argc, char**) {
    Module record{};
    initialize(record, record.exports);
    std::printf("%d\n", record.exports.create ? (argc > 1 ? 26 : 24) : 0);
}
