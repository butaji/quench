#include <cstdio>

struct Tree { const void* root; int value; };
struct Detector { Tree* state; };

static Tree make() {
    return {nullptr, 0};
}

static int run(int n) {
    Tree tree = make();
    Detector detector{&tree};
    detector.state->value = n;
    return detector.state->value;
}

int main(int argc, char**) {
    std::printf("%d\n", run(argc > 1 ? 26 : 24));
}
