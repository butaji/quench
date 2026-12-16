#include <cstdio>

int main(int argc, char**) {
    const int n = argc > 1 ? (argc > 2 ? 999998 : 2000000) : 0;
    int total = 0;
    for (int i = 1; i <= n; ++i) total ^= i;
    std::printf("%d\n", total);
}
