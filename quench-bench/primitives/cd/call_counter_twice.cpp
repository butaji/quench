#include <cstdio>
struct Owner { int storage; int last; };
static void step(Owner& v) { v.last = v.last + 1; }
int main(int argc, char**) {
    const int n = argc > 1 ? 5 : 3;
    Owner v{0, n};
    step(v);
    step(v);
    std::printf("%d\n", v.last);
}
