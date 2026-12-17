#include <cstdio>

struct Vector { double x; };
static double scale(double x) { return x * 2; }

static int run(int n) {
    const Vector v{n / 2.0};
    return scale(v.x) > 25 ? 26 : 24;
}

int main(int argc, char**) {
    std::printf("%d\n", run(argc > 1 ? 27 : 23));
}
