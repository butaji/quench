#include <cstdio>

int main(int argc, char**) {
    const int n = argc > 1 ? 5 : 3;
    int b[11] = {10};
    for (int i = 1; i <= n; ++i) b[i] = i;
    std::printf("%d\n", b[1]);
}
