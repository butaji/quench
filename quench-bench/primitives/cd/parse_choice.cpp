#include <charconv>
#include <cstdio>
#include <string_view>

int main(int argc, char**) {
    const int* optional_source = nullptr;
    const bool selected = optional_source != nullptr
        ? *optional_source > 1
        : argc > 1;
    const std::string_view text = selected ? "26" : "24";
    int value = 0;
    std::from_chars(text.data(), text.data() + text.size(), value, 10);
    std::printf("%d\n", value);
}
