// Grow an explicitly sized Vector and copy its prior dense storage on each resize.
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    long sum = 0;
    for (long round = atol(argv[1]); round > 0; round--) {
        long capacity = 10, last = 1;
        long *storage = malloc((size_t)capacity * sizeof(*storage));
        if (!storage) return 2;
        for (long i = 1; i <= 1000; i++) {
            if (last > capacity) {
                long larger_capacity = 2 * capacity;
                long *larger = malloc((size_t)larger_capacity * sizeof(*larger));
                if (!larger) { free(storage); return 2; }
                for (long j = 0; j < capacity; j++) larger[j] = storage[j];
                free(storage);
                storage = larger;
                capacity = larger_capacity;
            }
            storage[last - 1] = i;
            last++;
        }
        for (long i = 0; i < last - 1; i++) sum += storage[i];
        free(storage);
    }
    printf("%ld\n", sum);
}
