#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define safepoint() ((void)0)
static inline int64_t to_int(double x) { return x != x ? 0 : x >= 0x1p63 ? INT64_MAX : x < -0x1p63 ? INT64_MIN : (int64_t)x; }

static int64_t f_631817320(void);

static int64_t f_631817320(void) {
  int64_t vk1961 = 42;
  int64_t vk1962 = 0;
  int64_t vk1963 = 0;
  for (;;) {
    int64_t vk1964 = ((vk1961 * 1103) + 12345) % 65536;
    int64_t vk1965 = vk1962 + ((int64_t)((uint64_t)vk1964 % 10));
    int64_t vk1966 = vk1963 + 1;
    if (vk1966 < 3000) {
      vk1961 = vk1964;
      vk1962 = vk1965;
      vk1963 = vk1966;
    } else {
      return vk1965;
    }
  }
}

int main(void) {
  printf("%lld\n", (long long)f_631817320());
  return 0;
}
