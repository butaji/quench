#include <cstdio>
#include <cstdlib>
#include <vector>

int main(int argc, char** argv) {
    if (argc != 3) return 2;
    const int rounds = std::atoi(argv[1]), size = std::atoi(argv[2]);
    if (rounds < 0 || size < 1) return 2;

    long long count = 0;
    for (int r = 0; r < rounds; ++r) {
        std::vector<unsigned char> flags(size, 1);
        if (flags[r % size]) count += flags.size();
    }
    std::printf("%lld\n", count);
}
