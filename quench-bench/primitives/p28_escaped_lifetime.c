// OPS_PER_ITER=1000000
// C analogue of p28_escaped_lifetime.js: a global queue of 1000 nodes; each op mallocs a node at the tail and
// frees the one it dequeues from the head, so the peak is the live set's.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct Node { int32_t value; struct Node *next; } Node;
static Node *head, *tail;

static void enqueue(int32_t value) {
  Node *node = malloc(sizeof *node);
  if (!node) abort();
  node->value = value;
  node->next = NULL;
  if (!tail) head = node; else tail->next = node;
  tail = node;
}

static int32_t dequeue(void) {
  Node *node = head;
  head = node->next;
  if (!head) tail = NULL;
  int32_t value = node->value;
  free(node);
  return value;
}

static int32_t run_iter(void) {
  uint32_t sum = 0;
  for (int32_t k = 0; k < 1000000; k++) {
    enqueue(k);
    sum += (uint32_t)dequeue();
  }
  return (int32_t)sum;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  for (int32_t k = 0; k < 1000; k++) enqueue(k);
  uint32_t total = 0;
  for (long i = 0; i < n; i++) total += (uint32_t)run_iter();
  printf("p28_escaped_lifetime %d\n", (int32_t)total);
  return 0;
}
