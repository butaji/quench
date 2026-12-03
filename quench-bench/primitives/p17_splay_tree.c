// OPS_PER_ITER=501024
// C analogue of p17_splay_tree.js: malloc'd {key, value, left, right} nodes, the same top-down splay_, removed nodes freed. One op = one SplayTree call.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#define NOINL __attribute__((noinline))
#define BODY_BARRIER() __asm__ volatile("" ::: "memory")
#define ESCAPE(p) __asm__ volatile("" : : "r"(p) : "memory")

typedef struct Node { int32_t key; int32_t value; struct Node *left; struct Node *right; } Node;
typedef struct { Node *root; } SplayTree;

static Node *new_node(int32_t key, int32_t value) {
  Node *node = malloc(sizeof(Node));
  if (node == NULL) { fprintf(stderr, "out of memory\n"); exit(1); }
  node->key = key;
  node->value = value;
  node->left = NULL;
  node->right = NULL;
  return node;
}

static int32_t NOINL is_empty(SplayTree *t) { return t->root == NULL; }

static void NOINL splay(SplayTree *t, int32_t key) {
  if (is_empty(t)) return;
  Node dummy = {0, 0, NULL, NULL};
  Node *left = &dummy, *right = &dummy;
  Node *current = t->root;
  for (;;) {
    if (key < current->key) {
      if (current->left == NULL) break;
      if (key < current->left->key) {
        Node *tmp = current->left;
        current->left = tmp->right;
        tmp->right = current;
        current = tmp;
        if (current->left == NULL) break;
      }
      right->left = current;
      right = current;
      current = current->left;
    } else if (key > current->key) {
      if (current->right == NULL) break;
      if (key > current->right->key) {
        Node *tmp = current->right;
        current->right = tmp->left;
        tmp->left = current;
        current = tmp;
        if (current->right == NULL) break;
      }
      left->right = current;
      left = current;
      current = current->right;
    } else {
      break;
    }
  }
  left->right = current->left;
  right->left = current->right;
  current->left = dummy.right;
  current->right = dummy.left;
  t->root = current;
}

static Node *NOINL find_max(Node *start) {
  Node *current = start;
  while (current->right != NULL) current = current->right;
  return current;
}

static void NOINL tree_insert(SplayTree *t, int32_t key, int32_t value) {
  if (is_empty(t)) {
    t->root = new_node(key, value);
    return;
  }
  splay(t, key);
  if (t->root->key == key) return;
  Node *node = new_node(key, value);
  if (key > t->root->key) {
    node->left = t->root;
    node->right = t->root->right;
    t->root->right = NULL;
  } else {
    node->right = t->root;
    node->left = t->root->left;
    t->root->left = NULL;
  }
  t->root = node;
}

/* Returns the removed node (not freed; the caller owns it). */
static Node *NOINL tree_remove(SplayTree *t, int32_t key) {
  if (is_empty(t)) { fprintf(stderr, "Key not found\n"); exit(1); }
  splay(t, key);
  if (t->root->key != key) { fprintf(stderr, "Key not found\n"); exit(1); }
  Node *removed = t->root;
  if (t->root->left == NULL) {
    t->root = t->root->right;
  } else {
    Node *right = t->root->right;
    t->root = t->root->left;
    splay(t, key);
    t->root->right = right;
  }
  return removed;
}

static Node *NOINL tree_find(SplayTree *t, int32_t key) {
  if (is_empty(t)) return NULL;
  splay(t, key);
  return t->root->key == key ? t->root : NULL;
}

static Node *NOINL tree_find_greatest_less_than(SplayTree *t, int32_t key) {
  if (is_empty(t)) return NULL;
  splay(t, key);
  if (t->root->key < key) return t->root;
  if (t->root->left != NULL) return find_max(t->root->left);
  return NULL;
}

static void free_subtree(Node *node) {
  if (node == NULL) return;
  free_subtree(node->left);
  free_subtree(node->right);
  free(node);
}

static uint32_t mix(uint32_t h, int32_t v) { return h * 31u + (uint32_t)v; }

static int32_t run_iter(void) {
  SplayTree tree = {NULL};
  ESCAPE(&tree);
  int32_t seed = 1;
  uint32_t h = 0;
  for (int32_t i = 0; i < 1024; i++) {
    seed = (int32_t)((uint32_t)seed * 69069u + 1u);
    tree_insert(&tree, seed & 0x7fffffff, i);
  }
  for (int32_t r = 0; r < 125000; r++) {
    BODY_BARRIER();
    seed = (int32_t)((uint32_t)seed * 69069u + 1u);
    int32_t key = seed & 0x7fffffff;
    Node *g = tree_find_greatest_less_than(&tree, key);
    h = mix(h, g == NULL ? -1 : g->key);
    tree_insert(&tree, key, r);
    Node *removed = tree_remove(&tree, g == NULL ? key : g->key);
    h = mix(h, removed->key);
    free(removed);
    Node *f = tree_find(&tree, key);
    h = mix(h, f == NULL ? -1 : f->key);
  }
  free_subtree(tree.root);
  return (int32_t)h;
}

int main(int argc, char **argv) {
  if (argc < 2) { fprintf(stderr, "usage: %s N\n", argv[0]); return 2; }
  long n = atol(argv[1]);
  uint32_t sum = 0;
  for (long i = 0; i < n; i++) sum += (uint32_t)run_iter();
  printf("p17_splay_tree %d\n", (int32_t)sum);
  return 0;
}
