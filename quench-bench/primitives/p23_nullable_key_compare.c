// OPS_PER_ITER=26624
// C analogue of p23_nullable_key_compare.js: malloc'd nodes with a double key, every leaf pointing at one sentinel
// whose key is 0.0 (the numeric value of JS null in the relational compares). Same LCG keys, same insert and find
// descent, same probe counts. One op = one tree call (insert or find).
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

typedef struct Node { double key; int32_t value; struct Node *left, *right; } Node;
typedef struct { Node *nil; Node *root; int64_t probes; } Tree;

static Node *new_node(double key, int32_t value, Node *nil) {
  Node *node = malloc(sizeof *node);
  if (node == NULL) abort();
  node->key = key;
  node->value = value;
  node->left = nil;
  node->right = nil;
  return node;
}

static void NOINL tree_insert(Tree *t, double key, int32_t value) {
  Node *node = new_node(key, value, t->nil);
  if (t->root == t->nil) {
    t->root = node;
    return;
  }
  Node *cur = t->root;
  for (;;) {
    if (key < cur->key) {
      if (cur->left == t->nil) {
        cur->left = node;
        return;
      }
      cur = cur->left;
    } else {
      if (cur->right == t->nil) {
        cur->right = node;
        return;
      }
      cur = cur->right;
    }
  }
}

static int32_t NOINL tree_find(Tree *t, double key) {
  Node *cur = t->root;
  int64_t probes = 0;
  while (cur != t->nil) {
    probes++;
    if (key > cur->key) {
      if (key > cur->right->key) probes++;
      cur = cur->right;
    } else if (key < cur->key) {
      if (key < cur->left->key) probes++;
      cur = cur->left;
    } else {
      t->probes += probes;
      return cur->value;
    }
  }
  t->probes += probes;
  return -1;
}

static int32_t run_iter(void) {
  Node nil_node = {0.0, 0, NULL, NULL};
  nil_node.left = &nil_node;
  nil_node.right = &nil_node;
  Tree t = {&nil_node, &nil_node, 0};
  ESCAPE(&t);
  int32_t seed = 1;
  uint32_t h = 0;
  for (int32_t i = 0; i < 2048; i++) {
    seed = (int32_t)((uint32_t)seed * 69069u + 1u);
    tree_insert(&t, (double)(seed & 0x7fffffff) / 2147483648.0, i);
  }
  for (int32_t r = 0; r < 8192; r++) {
    BODY_BARRIER();
    seed = (int32_t)((uint32_t)seed * 69069u + 1u);
    double key = (double)(seed & 0x7fffffff) / 2147483648.0;
    tree_insert(&t, key, r);
    int32_t f = tree_find(&t, key);
    seed = (int32_t)((uint32_t)seed * 69069u + 1u);
    double miss = (double)(seed & 0x7fffffff) / 2147483648.0;
    int32_t g = tree_find(&t, miss);
    h = h * 31u + (uint32_t)f + (uint32_t)g;
  }
  h += (uint32_t)t.probes;
  /* free every node except the sentinel (the nodes form a tree reached from t.root) */
  Node *stack[4096];
  int32_t sp = 0;
  if (t.root != t.nil) stack[sp++] = t.root;
  while (sp > 0) {
    Node *x = stack[--sp];
    if (x->left != t.nil) stack[sp++] = x->left;
    if (x->right != t.nil) stack[sp++] = x->right;
    free(x);
  }
  return (int32_t)h;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p23_nullable_key_compare %d\n", (int32_t)sum);
  return 0;
}
