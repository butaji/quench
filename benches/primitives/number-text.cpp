#include <charconv>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <string>
#include <system_error>

static uint32_t next(uint32_t s) {
    s = s + 0x7ed55d16u + (s << 12);
    s = s ^ 0xc761c23cu ^ (s >> 19);
    s = s + 0x165667b1u + (s << 5);
    s = s + 0xd3a2646cu ^ (s << 9);
    s = s + 0xfd7046c5u + (s << 3);
    s = s ^ 0xb55a4f09u ^ (s >> 16);
    return s;
}

// Match ECMAScript's decimal interval [1e-6, 1e21) and exponent spelling.
static std::string js_text(double x) {
    if (x == 0) return "0";
    char raw[64];
    auto [end, error] = std::to_chars(raw, raw + sizeof raw, x, std::chars_format::general);
    if (error != std::errc{}) std::abort();
    std::string text(raw, end);
    size_t ep = text.find('e');
    if (ep == std::string::npos) return text;
    int exponent = std::stoi(text.substr(ep + 1));
    std::string mantissa = text.substr(0, ep);
    if (exponent >= -6 && exponent < 21) {
        bool negative = mantissa[0] == '-';
        if (negative) mantissa.erase(0, 1);
        size_t dot = mantissa.find('.');
        int before = dot == std::string::npos ? int(mantissa.size()) : int(dot);
        if (dot != std::string::npos) mantissa.erase(dot, 1);
        int point = before + exponent;
        std::string result = negative ? "-" : "";
        if (point <= 0) return result + "0." + std::string(-point, '0') + mantissa;
        if (point >= int(mantissa.size())) return result + mantissa + std::string(point - int(mantissa.size()), '0');
        return result + mantissa.substr(0, point) + "." + mantissa.substr(point);
    }
    return mantissa + "e" + (exponent >= 0 ? "+" : "") + std::to_string(exponent);
}


int main(int argc, char **argv) {
    uint32_t seed = 49734321;
    if (argc > 1 && std::string(argv[1]) == "strings") {
        const double edges[] = {0, -0.0, 1e-7, 1e-6, 1e-5, 1e20, 1e21, -1e-7, -1e-6, -1e-5, -1e20, -1e21, 1.2345678901234567, 9007199254740991.0};
        for (double x : edges) std::puts(js_text(x).c_str());
        for (int i = 0; i < 8192; ++i) {
            seed = next(seed);
            std::puts(js_text(double(seed & 0x0fffffffu) / 0x10000000).c_str());
        }
        return 0;
    }
    long rounds = argc > 1 ? std::strtol(argv[1], nullptr, 10) : 0;
    uint64_t total = 0;
    for (long round = 0; round < rounds; ++round) {
        for (int i = 0; i < 8192; ++i) {
            seed = next(seed);
            std::string text = js_text(double(seed & 0x0fffffffu) / 0x10000000);
            total += uint64_t(i + 1) * text.size();
        }
    }
    std::printf("%llu\n", static_cast<unsigned long long>(total));
}
