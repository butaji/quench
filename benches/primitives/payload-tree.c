// Payload tree of depth 5 as in Splay: 32 leaves, each with ten ints and a string built from the key; 64 ring slots, old trees freed.
// One step is one node built (63 per round).
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct Node {
  struct Node *left, *right;
  int *array;
  char *string;
  size_t slen;
} Node;

static Node *generate(int depth, const char *tag, size_t taglen) {
  Node *n = malloc(sizeof *n);
  if (depth == 0) {
    n->left = n->right = NULL;
    n->array = malloc(10 * sizeof(int));
    for (int k = 0; k < 10; k++) n->array[k] = k;
    n->slen = 15 + taglen + 13;
    n->string = malloc(n->slen + 1);
    memcpy(n->string, "String for key ", 15);
    memcpy(n->string + 15, tag, taglen);
    memcpy(n->string + 15 + taglen, " in leaf node", 13);
    n->string[n->slen] = 0;
  } else {
    n->array = NULL;
    n->string = NULL;
    n->left = generate(depth - 1, tag, taglen);
    n->right = generate(depth - 1, tag, taglen);
  }
  return n;
}

static void release(Node *n) {
  if (!n) return;
  if (n->array) {
    free(n->array);
    free(n->string);
  } else {
    release(n->left);
    release(n->right);
  }
  free(n);
}

static long sum_tree(const Node *n) {
  if (n->array) {
    long s = (long)n->slen;
    for (int k = 0; k < 10; k++) s += n->array[k];
    return s;
  }
  return sum_tree(n->left) + sum_tree(n->right);
}

int main(int count, char **args) {
  long rounds = atol(args[1]), total = 0, x = 7;
  Node *slots[64] = {0};
  for (long r = 0; r < rounds; r++) {
    char tag[16];
    x = (x * 1103 + 12345) % 65536;
    int taglen = snprintf(tag, sizeof tag, "%ld", x);
    Node *old = slots[r % 64];
    release(old);
    slots[r % 64] = generate(5, tag, (size_t)taglen);
    total += sum_tree(slots[r % 64]);
  }
  printf("%ld\n", total);
}
