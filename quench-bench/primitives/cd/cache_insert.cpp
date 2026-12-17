#include <cstdio>
#include <string_view>

int main(int argc, char**) {
    struct Entry { std::string_view key; int value; };
    Entry cache{};
    auto load = [&](std::string_view name, int value) {
        if (cache.key != name) cache = {name, value};
        return cache.value;
    };
    std::printf("%d\n", load("cd", argc > 1 ? 26 : 24));
}
