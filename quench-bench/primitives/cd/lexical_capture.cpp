#include <cstdio>
#include <unordered_map>
#include <string>

int main(int argc, char**) {
    std::unordered_map<std::string, int> modules;
    std::unordered_map<std::string, int> loaded;
    const auto lookup = [&modules, &loaded](const std::string& name) -> int* {
        auto found = loaded.find(name);
        if (found != loaded.end()) return &found->second;
        auto module = modules.find(name);
        return module == modules.end() ? nullptr : &module->second;
    };
    (void)lookup;
    std::printf("%d\n", argc > 1 ? 26 : 24);
}
