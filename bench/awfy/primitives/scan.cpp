#include <cstdio>
#include <cstdlib>
#include <vector>

int main(int argc, char** argv) {
  if (argc != 3) return 2;
  const int rounds = std::atoi(argv[1]);
  const int size = std::atoi(argv[2]);
  if (rounds < 0 || size < 1) return 2;

  std::vector<unsigned char> flags(size, 1);
  long long count = 0, sum = 0;
  for (int r = 0; r < rounds; ++r) {
    flags[r % size] ^= 1;
    for (int slot = 0; slot < size; ++slot) {
      if (flags[slot]) {
        ++count;
        sum += slot + 1;
      }
    }
  }
  std::printf("%lld\t%lld\n", count, sum);
}
