#include <cstdio>

static int consume(int a, int b) { return a + b; }

static int run(int n) {
    const int frame[] = {7, n};
    return consume(frame[0], frame[1]);
}

int main(int argc, char**) {
    std::printf("%d\n", run(argc > 1 ? 19 : 17));
}
