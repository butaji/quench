#include <cstdio>

int main(int argc, char**) {
    int storage = (argc > 1) ? 6 : 10;
    for (int i = 0; i < 13; ++i) {
        if (storage < 1000) {
            storage = 2 * storage;
        }
    }
    std::printf("%d\n", storage);
    return 0;
}
