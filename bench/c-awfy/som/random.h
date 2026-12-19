#pragma once

class Random {
 private:
  int32_t seed{74755};

 public:
  Random() = default;
  explicit Random(int32_t initial_seed) : seed(initial_seed) {}

  int32_t next() {
    seed = ((seed * 1309) + 13849) & 65535;
    return seed;
  }
};
