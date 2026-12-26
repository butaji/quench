#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define safepoint() ((void)0)
static inline int64_t to_int(double x) { return x != x ? 0 : x >= 0x1p63 ? INT64_MAX : x < -0x1p63 ? INT64_MIN : (int64_t)x; }

static int64_t f_560754770(void);

static int64_t f_560754770(void) {
  int64_t vk1257 = 0;
  int64_t vk1258 = 0;
  for (;;) {
    int64_t vk1321;
    int64_t vk1322;
    int64_t vk1323;
    if (vk1257 == 3000) {
      return vk1258;
    }
    int64_t vk1259 = vk1257 + 1;
    if (0 < vk1259) {
      vk1321 = vk1259;
      vk1322 = vk1259;
      vk1323 = vk1258;
      f_979279030:;
      {
        int64_t vk1325 = vk1321 / 10;
        int64_t vk1324 = vk1323 + (vk1321 - vk1325 * 10);
        if (0 < vk1325) {
          vk1321 = vk1325;
          vk1323 = vk1324;
          goto f_979279030;
        } else {
          vk1257 = vk1322;
          vk1258 = vk1324;
        }
      }
    } else {
      vk1257 = vk1259;
    }
  }
}

int main(void) {
  printf("%lld\n", (long long)f_560754770());
  return 0;
}
