#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define safepoint() ((void)0)
static inline int64_t to_int(double x) { return x != x ? 0 : x >= 0x1p63 ? INT64_MAX : x < -0x1p63 ? INT64_MIN : (int64_t)x; }

static int64_t f_669662918(void);

static int64_t f_669662918(void) {
  int64_t vk13905 = 2;
  int64_t vk13906 = 0;
  for (;;) {
    int64_t vk11537;
    int64_t vk11538;
    int64_t vk13907 = vk13906 + 1;
    if (vk13905 == 3000) {
      return vk13907;
    }
    vk11537 = vk13905;
    vk11538 = vk13907;
    f_700394844:;
    {
      int64_t vk11473;
      int64_t vk11474;
      int64_t vk11475;
      int64_t vk11539 = vk11537 + 1;
      if (4 <= vk11539) {
        if ((vk11539 % 2) == 0) {
          if (vk11539 == 3000) {
            return vk11538;
          }
          vk11537 = vk11539;
          goto f_700394844;
        } else {
          if (9 <= vk11539) {
            vk11473 = 3;
            vk11474 = vk11539;
            vk11475 = vk11538;
            f_618771737:;
            {
              if (({ int64_t value;  int64_t vk11476 = vk11474 % vk11473;
 value = (vk11476 < 0) ? (vk11476 + vk11473) : vk11476;
value; }) == 0) {
                if (vk11474 == 3000) {
                  return vk11475;
                }
                vk11537 = vk11474;
                vk11538 = vk11475;
                goto f_700394844;
              } else {
                int64_t vk11477 = vk11473 + 1;
                if ((vk11477 * vk11477) <= vk11474) {
                  vk11473 = vk11477;
                  goto f_618771737;
                } else {
                  vk13905 = vk11474;
                  vk13906 = vk11475;
                }
              }
            }
          } else {
            vk13905 = vk11539;
            vk13906 = vk11538;
          }
        }
      } else {
        vk13905 = vk11539;
        vk13906 = vk11538;
      }
    }
  }
}

int main(void) {
  printf("%lld\n", (long long)f_669662918());
  return 0;
}
