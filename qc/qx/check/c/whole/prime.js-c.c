#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define safepoint() ((void)0)
static inline int64_t to_int(double x) { return x != x ? 0 : x >= 0x1p63 ? INT64_MAX : x < -0x1p63 ? INT64_MIN : (int64_t)x; }

static int64_t f_196911421(void);
static int64_t f_240411668(int64_t vk3321);

static int64_t f_196911421(void) {
  int64_t vk31153 = 0;
  int64_t vk31154 = 2;
  for (;;) {
    if (vk31154 < 3000) {
      vk31153 = vk31153 + ((4 <= vk31154) ? ((((int64_t)((uint64_t)vk31154 % 2)) == 0) ? 0 : f_240411668(vk31154)) : 1);
      vk31154 = vk31154 + 1;
    } else {
      return vk31153;
    }
  }
}

static int64_t f_240411668(int64_t vk3321) {
  int64_t vk3322 = 3;
  for (;;) {
    if ((vk3322 * vk3322) <= vk3321) {
      if ((vk3321 % vk3322) == 0) {
        return 0;
      }
      vk3322 = vk3322 + 1;
    } else {
      return 1;
    }
  }
}

int main(void) {
  printf("%lld\n", (long long)f_196911421());
  return 0;
}
