#include <cstdio>

struct Vector { double x; };
static double scale(double x) { return x * 2; }

static int run(bool present) {
    const Vector v{present ? 13.5 : 11.5};
    return scale(v.x) > 25 ? 26 : 24;
}

int main(int argc, char**) {
    std::printf("%d\n", run(argc > 1));
}
