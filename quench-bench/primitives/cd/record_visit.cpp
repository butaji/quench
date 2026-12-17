#include <cstdio>

struct Aircraft { int callsign; };

static int consume(const Aircraft* a) { return a->callsign; }

static int run(const Aircraft* a) {
    const Aircraft* frame[] = {a};
    return consume(frame[0]);
}

int main(int argc, char**) {
    const Aircraft aircraft{argc > 1 ? 26 : 24};
    std::printf("%d\n", run(&aircraft));
}
