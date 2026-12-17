#include <cstdio>

int main(int argc, char**) {
    const int n = argc > 1 ? 5 : 3;
    int a[6] = {10};
    int b[6] = {10};
    a[n] = n;
    b[n] = a[n];
    std::printf("%d\n", b[n]);
}
