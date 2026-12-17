#include <cstdio>
#include <string_view>

static int load(std::string_view name, int value) {
    if (name.substr(0, 2) == "./") name.remove_prefix(2);
    return name == "cd" ? value : 0;
}

int main(int argc, char**) {
    std::printf("%d\n", load("./cd", argc > 1 ? 26 : 24));
}
