#include <math.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <valgrind/callgrind.h>
#define PLAIN
static __attribute__((noinline)) void count_from(void) { CALLGRIND_ZERO_STATS; }
static __attribute__((noinline)) void count_to(const char *form, ...) {
  CALLGRIND_DUMP_STATS;
  va_list as;
  va_start(as, form);
  vprintf(form, as);
  va_end(as);
}
#define printf(form, ...) (count_from(), count_to(form, ##__VA_ARGS__))
