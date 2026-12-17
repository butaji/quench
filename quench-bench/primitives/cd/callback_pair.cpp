#include <cstdio>

template<class Fn> static void visit(Fn fn) { fn(); }
template<class Fn> static void observe(Fn fn) { fn(); }

static int update() {
    struct { int x; } record{0}, output{0};
    visit([&] { record.x = 24; });
    observe([&] { output.x = record.x; });
    return output.x;
}

int main(int argc, char**) {
    int result = 0;
    for (int i = 0; i < 2; ++i) result = update();
    std::printf("%d\n", result + (argc > 1 ? 2 : 0));
}
