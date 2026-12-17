#include <cstdio>
#include <string_view>

struct Child { int x; };
struct Owner { Child* exports; };
struct Module {
    std::string_view name;
    void (*initialize)(Owner&, Child&, int);
};

int main(int argc, char**) {
    const Module modules[] = {{"cd", [](Owner&, Child& child, int n) { child.x = n; }}};
    auto load = [&](std::string_view name, int n) {
        Child child{};
        Owner owner{&child};
        for (const auto& module : modules) {
            if (module.name == name) {
                module.initialize(owner, *owner.exports, n);
                return owner.exports->x;
            }
        }
        return -1;
    };
    std::printf("%d\n", load("cd", argc > 1 ? 26 : 24));
}
