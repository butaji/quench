#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define safepoint() ((void)0)
static inline int64_t to_int(double x) { return x != x ? 0 : x >= 0x1p63 ? INT64_MAX : x < -0x1p63 ? INT64_MIN : (int64_t)x; }

static int64_t f_684918963(void);

static int64_t f_684918963(void) {
  int64_t vk365 = 0;
  int64_t vk366 = 0;
  for (;;) {
    int64_t vk3513;
    int64_t vk3514;
    int64_t vk3515;
    if (vk366 < 3000) {
      vk3513 = vk365;
      vk3514 = vk366;
      vk3515 = vk366;
      f_528302758:;
      {
        if (0 < vk3515) {
          int64_t vk3515_by_10 = ((int64_t)((uint64_t)vk3515 / 10));
          vk3513 = vk3513 + (vk3515 - vk3515_by_10 * 10);
          vk3515 = vk3515_by_10;
          goto f_528302758;
        } else {
          vk365 = vk3513;
          vk366 = vk3514 + 1;
        }
      }
    } else {
      return vk365;
    }
  }
}

int main(void) {
  printf("%lld\n", (long long)f_684918963());
  return 0;
}
