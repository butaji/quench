// OPS_PER_ITER=1022400
// C analogue of p7_ordered_collection.js: growable int32 array (malloc/realloc) with the same add, at, size and
// scan-and-compact remove, called non-inline like the JS method calls.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

typedef struct { int32_t *elms; int32_t length; int32_t capacity; } OrderedCollection;

static void NOINL oc_add(OrderedCollection *self, int32_t elm) {
  if (self->length == self->capacity) {
    self->capacity = self->capacity ? self->capacity * 2 : 8;
    self->elms = realloc(self->elms, sizeof(int32_t) * (size_t)self->capacity);
    if (self->elms == NULL) abort();
  }
  self->elms[self->length++] = elm;
}

static int32_t NOINL oc_at(const OrderedCollection *self, int32_t index) { return self->elms[index]; }

static int32_t NOINL oc_size(const OrderedCollection *self) { return self->length; }

static void NOINL oc_remove(OrderedCollection *self, int32_t elm) {
  int32_t index = 0, skipped = 0;
  for (int32_t i = 0; i < self->length; i++) {
    int32_t value = self->elms[i];
    if (value != elm) {
      self->elms[index] = value;
      index++;
    } else {
      skipped++;
    }
  }
  self->length -= skipped;
}

static int32_t run_iter(void) {
  uint32_t acc = 0;
  for (int32_t r = 0; r < 1800; r++) {
    BODY_BARRIER();
    OrderedCollection oc = {NULL, 0, 0};
    ESCAPE(&oc);
    for (int32_t i = 0; i < 64; i++) oc_add(&oc, (i * 7 + r) & 31);
    for (int32_t k = 0; k < 8; k++) oc_remove(&oc, (k * 3 + r) & 31);
    for (int32_t j = 0; j < oc_size(&oc); j++) acc += (uint32_t)(oc_at(&oc, j) * (j + 1));
    free(oc.elms);
  }
  return (int32_t)acc;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p7_ordered_collection %d\n", (int32_t)sum);
  return 0;
}
