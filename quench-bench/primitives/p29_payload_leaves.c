// OPS_PER_ITER=256000
// C analogue of p29_payload_leaves.js: a full ring of 256000 leaves, each a ten-int array and its key string, one
// replaced (freed, then a new one malloc'd) per op, as splay.c keeps its payload leaves.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define SLOTS 256000
typedef struct { int32_t array[10]; char *string; int32_t length; } Leaf;
static Leaf *ring[SLOTS];

static Leaf *leaf(int32_t key) {
  Leaf *l = malloc(sizeof *l);
  if (!l) abort();
  for (int i = 0; i < 10; i++) l->array[i] = i;
  char text[64];
  int length = snprintf(text, sizeof text, "String for key %d in leaf node", key);
  l->string = malloc(length + 1);
  if (!l->string) abort();
  memcpy(l->string, text, length + 1);
  l->length = length;
  return l;
}

static int32_t run_iter(void) {
  uint32_t sum = 0;
  for (int32_t k = 0; k < SLOTS; k++) {
    Leaf *old = ring[k];
    sum += (uint32_t)old->array[k % 10];
    free(old->string);
    free(old);
    ring[k] = leaf(k);
  }
  return (int32_t)sum;
}

int main(int argc, char **argv) {
  int n = argc > 1 ? atoi(argv[argc - 1]) : 1;
  for (int32_t j = 0; j < SLOTS; j++) ring[j] = leaf(j);
  uint32_t total = 0;
  for (int i = 0; i < n; i++) total += (uint32_t)run_iter();
  printf("p29_payload_leaves %d\n", (int32_t)total);
  return 0;
}
