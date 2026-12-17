#include <cstdio>
#include <string_view>

static int load(std::string_view name, int value) {
    if (name.substr(0, 2) == "./") name.remove_prefix(2);
    const struct { std::string_view key; int entry; } registry{"cd", value};
    return name == registry.key ? registry.entry : 0;
}

int main(int argc, char**) {
    std::printf("%d\n", load("./cd", argc > 1 ? 26 : 24));
}
