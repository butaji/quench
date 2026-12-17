#include <cstdio>

struct Child { int x; };
struct Owner { Child* exports; };

void initialize(Owner&, Child& child, int n) {
    child.x = n;
}

int main(int argc, char**) {
    Child child{};
    Owner owner{&child};
    initialize(owner, *owner.exports, argc > 1 ? 26 : 24);
    std::printf("%d\n", owner.exports->x);
}
