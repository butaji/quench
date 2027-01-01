#include <charconv>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <string>
#include <system_error>

#include "../native/js-number-string.hpp"

static uint32_t next(uint32_t s) {
    s = s + 0x7ed55d16u + (s << 12);
    s = s ^ 0xc761c23cu ^ (s >> 19);
    s = s + 0x165667b1u + (s << 5);
    s = s + 0xd3a2646cu ^ (s << 9);
    s = s + 0xfd7046c5u + (s << 3);
    s = s ^ 0xb55a4f09u ^ (s >> 16);
    return s;
}

int main(int argc, char **argv) {
    uint32_t seed = 49734321;
    if (argc > 1 && std::string(argv[1]) == "strings") {
        const double edges[] = {0, -0.0, 1e-7, 1e-6, 1e-5, 1e20, 1e21, -1e-7, -1e-6, -1e-5, -1e20, -1e21, 1.2345678901234567, 9007199254740991.0};
        for (double x : edges) std::puts(js_number::text(x).c_str());
        for (int i = 0; i < 8192; ++i) {
            seed = next(seed);
            std::puts(js_number::text(double(seed & 0x0fffffffu) / 0x10000000).c_str());
        }
        return 0;
    }
    long rounds = argc > 1 ? std::strtol(argv[1], nullptr, 10) : 0;
    uint64_t total = 0;
    for (long round = 0; round < rounds; ++round) {
        for (int i = 0; i < 8192; ++i) {
            seed = next(seed);
            std::string text = js_number::text(double(seed & 0x0fffffffu) / 0x10000000);
            total += uint64_t(i + 1) * text.size();
        }
    }
    std::printf("%llu\n", static_cast<unsigned long long>(total));
}
