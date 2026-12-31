// NBody, Bounce and RayTrace: compute all 120 squared distances among sixteen points.
#include <stdio.h>
#include <stdlib.h>
#if defined(__AVX2__)
#include <immintrin.h>
#endif

int main(int argc, char **argv) {
    long rounds = argc > 1 ? strtol(argv[1], NULL, 10) : 0;
    long long checksum = 0;
#if defined(__AVX2__)
    const __m256i lane = _mm256_setr_epi32(0, 1, 2, 3, 4, 5, 6, 7);
#endif
    for (long round = 0; round < rounds; ++round) {
        int x[16], y[16], z[16];
#if !defined(__AVX2__)
        int distances[120], count = 0;
#endif
        int a = (int)(round % 97);
        int b = (int)(round % 89);
        int c = (int)(round % 101);
        for (int i = 0; i < 16; ++i) {
            x[i] = (i * 17 + a * 3) % 97 - 48;
            y[i] = (i * i * 5 + b * 7) % 89 - 44;
            z[i] = (i * 11 + c * c * 3) % 101 - 50;
        }
#if defined(__AVX2__)
        // Each squared distance is at most 26,960. A lane gets at most 22
        // distances across both blocks, so the 32-bit vector sum cannot overflow.
        __m256i sum0 = _mm256_setzero_si256();
        __m256i sum8 = _mm256_setzero_si256();
        for (int i = 0; i < 16; ++i) {
            __m256i xi = _mm256_set1_epi32(x[i]);
            __m256i yi = _mm256_set1_epi32(y[i]);
            __m256i zi = _mm256_set1_epi32(z[i]);
            int first = i < 7 ? 0 : 8;
            for (int base = first; base < 16; base += 8) {
                __m256i dx = _mm256_sub_epi32(_mm256_loadu_si256((const __m256i *)(x + base)), xi);
                __m256i dy = _mm256_sub_epi32(_mm256_loadu_si256((const __m256i *)(y + base)), yi);
                __m256i dz = _mm256_sub_epi32(_mm256_loadu_si256((const __m256i *)(z + base)), zi);
                __m256i d2 = _mm256_add_epi32(_mm256_add_epi32(_mm256_mullo_epi32(dx, dx), _mm256_mullo_epi32(dy, dy)), _mm256_mullo_epi32(dz, dz));
                __m256i greater = _mm256_cmpgt_epi32(_mm256_add_epi32(lane, _mm256_set1_epi32(base)), _mm256_set1_epi32(i));
                d2 = _mm256_and_si256(d2, greater);
                if (base == 0) sum0 = _mm256_add_epi32(sum0, d2);
                else sum8 = _mm256_add_epi32(sum8, d2);
            }
        }
        __m256i sum = _mm256_add_epi32(sum0, sum8);
        __m128i half = _mm_add_epi32(_mm256_castsi256_si128(sum), _mm256_extracti128_si256(sum, 1));
        half = _mm_hadd_epi32(half, half);
        half = _mm_hadd_epi32(half, half);
        checksum += _mm_cvtsi128_si32(half);
#else
        for (int i = 0; i < 16; ++i)
            for (int j = i + 1; j < 16; ++j) {
                int dx = x[i] - x[j], dy = y[i] - y[j], dz = z[i] - z[j];
                distances[count++] = dx * dx + dy * dy + dz * dz;
            }
        for (int k = 0; k < count; ++k) checksum += distances[k];
#endif
    }
    printf("%lld\n", checksum);
    return 0;
}
