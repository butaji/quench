#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define safepoint() ((void)0)
static inline int64_t to_int(double x) { return x != x ? 0 : x >= 0x1p63 ? INT64_MAX : x < -0x1p63 ? INT64_MIN : (int64_t)x; }

static int64_t f_149855204(void);

static int64_t f_149855204(void) {
  int64_t vk1257 = 0;
  int64_t vk1258 = 0;
  for (;;) {
    int64_t vk1259 = vk1257 + ((int64_t)((uint64_t)vk1258 % 7));
    int64_t vk1260 = vk1258 + 1;
    if (vk1260 < 3000) {
      vk1257 = vk1259;
      vk1258 = vk1260;
    } else {
      return vk1259;
    }
  }
}

int main(void) {
  printf("%lld\n", (long long)f_149855204());
  return 0;
}
