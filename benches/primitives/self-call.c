// Calls that no compiler may leave out.
#include <stdio.h>
#include <stdlib.h>
static long count;
__attribute__((noinline)) static void permute(long n) {
    count++;
    if (n) {
        __asm__ volatile("");
        permute(n - 1);
        for (long i = n - 1; i >= 1; i--) permute(n - 1);
    }
}
int main(int c, char **v) {
    for (long r = atol(v[1]); r > 0; r--) { permute(6); permute(6); permute(6); permute(6); }
    printf("%ld\n", count);
}
