#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define safepoint() ((void)0)
static inline int64_t to_int(double x) { return x != x ? 0 : x >= 0x1p63 ? INT64_MAX : x < -0x1p63 ? INT64_MIN : (int64_t)x; }

static int64_t f_973845550(void);
static int64_t f_612404851(int64_t vk33521, int64_t vk33522);
static int64_t f_360725496(int64_t vk3961, int64_t vk3962);

static int64_t f_973845550(void) {
  int64_t vk31281 = 0;
  int64_t vk31282 = 1;
  for (;;) {
    if (vk31282 < 2000) {
      vk31281 = f_612404851(vk31281, vk31282);
      vk31282 = vk31282 + 1;
    } else {
      return vk31281;
    }
  }
}

static int64_t f_612404851(int64_t vk33521, int64_t vk33522) {
  int64_t vk33523 = 1;
  for (;;) {
    if (vk33523 < 1000) {
      vk33521 = vk33521 + f_360725496(vk33522, vk33523);
      vk33523 = vk33523 + 1;
    } else {
      return vk33521;
    }
  }
}

static int64_t f_360725496(int64_t vk3961, int64_t vk3962) {
  for (;;) {
    if (vk3962 == 0) {
      return vk3961;
    }
    int64_t next_vk3961 = vk3962;
    int64_t next_vk3962 = vk3961 % vk3962;
    vk3961 = next_vk3961;
    vk3962 = next_vk3962;
  }
}

int main(void) {
  printf("%lld\n", (long long)f_973845550());
  return 0;
}
