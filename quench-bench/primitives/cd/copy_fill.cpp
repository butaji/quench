#include <cstdio>

int main(int argc, char**) {
    const int n = argc > 1 ? 5 : 3;
    int a[11] = {10};
    int b[11] = {10};
    for (int i = 1; i <= n; ++i) a[i] = i;
    for (int i = 1; i <= n; ++i) b[i] = a[i];
    std::printf("%d\n", b[1]);
}
