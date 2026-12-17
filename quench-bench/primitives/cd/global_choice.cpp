#include <cstdio>

int main(int argc, char**) {
    const int* optional_source = nullptr;
    const bool selected = optional_source != nullptr
        ? *optional_source > 1
        : argc > 1;
    std::printf("%d\n", selected ? 26 : 24);
}
