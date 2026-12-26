#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define safepoint() ((void)0)
static inline int64_t to_int(double x) { return x != x ? 0 : x >= 0x1p63 ? INT64_MAX : x < -0x1p63 ? INT64_MIN : (int64_t)x; }

static int64_t f_215721783(void);
static int64_t f_50879286(int64_t vk1449, int64_t vk1451);

static int64_t f_215721783(void) {
  int64_t vk165 = 0;
  int64_t vk166 = 0;
  for (;;) {
    if (vk166 < 3000) {
      vk165 = (vk165 + f_50879286((vk166 * vk166) % 1000003, vk166)) % 1000003;
      vk166 = vk166 + 1;
    } else {
      return vk165;
    }
  }
}

static int64_t f_50879286(int64_t vk1449, int64_t vk1451) {
  int64_t vk1450 = 32768;
  for (;;) {
    if (0 < vk1450) {
      int64_t vk1452 = (((int64_t)((uint64_t)vk1450 % 2)) == 1) ? ((vk1451 * vk1449) % 1000003) : vk1451;
      vk1449 = (vk1449 * vk1449) % 1000003;
      vk1450 = (vk1450 - ((int64_t)((uint64_t)vk1450 % 2))) / 2;
      vk1451 = vk1452;
    } else {
      return vk1451;
    }
  }
}

int main(void) {
  printf("%lld\n", (long long)f_215721783());
  return 0;
}
