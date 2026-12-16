#include <cstdio>
static auto make(int limit) {
    return [limit](int value) { return value < limit; };
}
int main(int argc, char**) {
    auto test = make(1000003);
    int n = argc > 1 ? 2000000 : 0;
    int offset = argc > 2 ? 5 : 0;
    int total = 0;
    for (int i = 1; i <= n; ++i) {
        if (test(i + offset)) total ^= i;
    }
    std::printf("%d\n", total);
}
