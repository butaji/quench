#include <cstdio>

struct Array { double n; };

static int capacity(const Array& v) {
    return v.n > 9 ? 1 : 0;
}

int main(int argc, char**) {
    const Array a{6}, b{10.5};
    const Array& v=argc>1 ? a : b;
    std::printf("%d\n",capacity(v));
}
