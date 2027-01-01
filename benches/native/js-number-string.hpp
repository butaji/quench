#pragma once

#include <charconv>
#include <cstdlib>
#include <string>
#include <system_error>

namespace js_number {
// Match ECMAScript's decimal interval [1e-6, 1e21) and exponent spelling.
inline std::string text(double x) {
    if (x == 0) return "0";
    char raw[64];
    auto [end, error] = std::to_chars(raw, raw + sizeof raw, x, std::chars_format::general);
    if (error != std::errc{}) std::abort();
    std::string value(raw, end);
    const std::size_t ep = value.find('e');
    if (ep == std::string::npos) return value;
    const int exponent = std::stoi(value.substr(ep + 1));
    std::string mantissa = value.substr(0, ep);
    if (exponent >= -6 && exponent < 21) {
        const bool negative = mantissa[0] == '-';
        if (negative) mantissa.erase(0, 1);
        const std::size_t dot = mantissa.find('.');
        const int before = dot == std::string::npos ? static_cast<int>(mantissa.size()) : static_cast<int>(dot);
        if (dot != std::string::npos) mantissa.erase(dot, 1);
        const int point = before + exponent;
        const std::string sign = negative ? "-" : "";
        if (point <= 0) return sign + "0." + std::string(static_cast<std::size_t>(-point), '0') + mantissa;
        if (point >= static_cast<int>(mantissa.size()))
            return sign + mantissa + std::string(static_cast<std::size_t>(point - static_cast<int>(mantissa.size())), '0');
        return sign + mantissa.substr(0, static_cast<std::size_t>(point)) + "." + mantissa.substr(static_cast<std::size_t>(point));
    }
    return mantissa + "e" + (exponent >= 0 ? "+" : "") + std::to_string(exponent);
}
} // namespace js_number
