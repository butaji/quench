#include <cstdio>
#include <string_view>

int main(int argc, char**) {
    const std::string_view cache[] = {"cd"};
    auto contains = [&](std::string_view key) {
        for (auto entry : cache)
            if (entry == key) return true;
        return false;
    };
    const int hit = contains("cd") ? 24 : 0;
    const int miss = contains("absent") ? 0 : 26;
    std::printf("%d\n", argc > 1 ? miss : hit);
}
