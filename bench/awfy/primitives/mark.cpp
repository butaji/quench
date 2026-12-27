#include <array>
#include <cstdio>
#include <cstdlib>

int main(int argc, char** argv) {
  if (argc != 3) return 2;
  const int rounds = std::atoi(argv[1]);
  const int i = std::atoi(argv[2]);
  constexpr int size = 5000;
  if (rounds < 0 || i < 2 || i > size) return 2;
  std::array<bool, size> flags;
  flags.fill(true);
  for (int r = 0; r < rounds; ++r) {
    int k = i + i;
    while (k <= size) {
      flags[k - 1] = false;
      k += i;
    }
  }
  int count = 0, sum = 0;
  for (int slot = 0; slot < size; ++slot) {
    if (!flags[slot]) {
      ++count;
      sum += slot;
    }
  }
  std::printf("%d\t%d\n", count, sum);
}
