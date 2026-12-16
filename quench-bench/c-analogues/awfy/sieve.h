#pragma once

#include <any>
#include <vector>

#include "benchmark.h"

class Sieve : public Benchmark {
 public:
  std::any benchmark() override {
    const int32_t num_flags = 5000 * scale;
    std::vector<bool> flags(num_flags, true);

    return sieve(flags, num_flags);
  }

  bool verify_result(std::any result) override {
    return 669 == std::any_cast<int32_t>(result);
  }

 private:
  int32_t sieve(std::vector<bool> flags, int32_t size) {
    int32_t prime_count = 0;

    for (int32_t i = 2; i <= size; i += 1) {
      if (flags[i - 1]) {
        prime_count += 1;
        int k = i + i;
        while (k <= size) {
          flags[k - 1] = false;
          k += i;
        }
      }
    }
    return prime_count;
  }
};
