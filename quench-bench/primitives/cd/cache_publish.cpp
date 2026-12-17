#include <cstdio>
#include <string_view>

struct Child { int x; };
struct Owner { Child* exports; };

static void initialize(Owner&, Child& child, int value) { child.x = value; }

int main(int argc, char**) {
    struct Entry { std::string_view key; Child* exports; };
    Entry cache{};
    Child child{};
    auto load = [&](std::string_view name, int value) {
        if (cache.key != name) {
            Owner owner{&child};
            cache = {name, owner.exports};
            initialize(owner, *owner.exports, value);
            cache = {name, owner.exports};
        }
        return cache.exports->x;
    };
    std::printf("%d\n", load("cd", argc > 1 ? 26 : 24));
}
