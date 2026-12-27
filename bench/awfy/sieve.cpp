#include <algorithm>
#include <array>
#include <charconv>
#include <cstdint>
#include <cstdlib>
#include <cstdio>
#include <string_view>

#include "../are-we-fast-yet/benchmarks/C++/src/sieve.h"

namespace {

std::int32_t argument(int argc, char** argv, int index, std::int32_t fallback) {
  if (index >= argc) return fallback;

  const std::string_view text(argv[index]);
  std::int32_t value = 0;
  const auto [end, error] =
      std::from_chars(text.data(), text.data() + text.size(), value);
  return error == std::errc{} && end == text.data() + text.size() ? value
                                                                  : fallback;
}

}  // namespace

int main(int argc, char** argv) {
  const std::int32_t iterations = argument(argc, argv, 1, 1);
  const std::int32_t inner_iterations = argument(argc, argv, 2, 3000);
  // The upstream implementation fixes the sieve size at 5000 (scale 1).
  if (argc > 3 && std::strtod(argv[3], nullptr) != 1.0) return 2;
  Sieve benchmark;
  for (std::int32_t i = 0; i < iterations; ++i) {
    if (!benchmark.inner_benchmark_loop(inner_iterations)) {
      std::fputs("Sieve: incorrect result\n", stderr);
      return 1;
    }
  }

  std::printf("Sieve ok %d\n", iterations);
  return 0;
}
