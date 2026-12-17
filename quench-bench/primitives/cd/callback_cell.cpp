#include <cstdio>

template<class Fn> static void visit(Fn fn) { fn(); }

static int update() {
    struct { int x; } record{0};
    visit([&] { record.x = 24; });
    return record.x;
}

int main(int argc, char**) {
    int result = 0;
    for (int i = 0; i < 2; ++i) result = update();
    std::printf("%d\n", result + (argc > 1 ? 2 : 0));
}
