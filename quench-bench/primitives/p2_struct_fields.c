// OPS_PER_ITER=1000000
// C analogue of p2_struct_fields.js: malloc'd nodes, 1000 walks over a 1000-node list.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")

typedef struct Node { struct Node *link; int32_t val; } Node;

static int32_t run_iter(void) {
  Node *head = NULL;
  for (int32_t k = 0; k < 1000; k++) {
    Node *o = malloc(sizeof *o);
    if (!o) abort();
    o->link = head; o->val = k;
    head = o;
  }
  uint32_t sum = 0;
  for (int32_t w = 0; w < 1000; w++) {
    Node *p = head;
    while (p != NULL) {
      BODY_BARRIER();
      sum = sum + (uint32_t)p->val;
      p->val = (p->val + 1) & 0xffff;
      p = p->link;
    }
  }
  for (Node *o = head; o != NULL;) { Node *next = o->link; free(o); o = next; }
  return (int32_t)sum;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t total = 0;
  for (long i = 0; i < n; i++) total += (uint32_t)run_iter();
  printf("p2_struct_fields %d\n", (int32_t)total);
  return 0;
}
