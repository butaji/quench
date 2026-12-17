#include <cstdio>

static int value() { return 24; }

template<class Fn> static void visit(Fn fn) { return fn(value()); }
template<class Fn> static void observe(Fn fn) { return fn(value()); }

static int update() {
    struct { int x; } record{0}, output{0};
    visit([&](int x) { record.x = x; });
    observe([&](int) { output.x = record.x; });
    return output.x;
}

int main(int argc, char**) {
    int result = 0;
    for (int i = 0; i < 2; ++i) result = update();
    if (result != 24) return 1;
    std::printf("%d\n", result + (argc > 1 ? 2 : 0));
}
