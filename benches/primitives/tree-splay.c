#include <stdio.h>
#include <stdlib.h>

typedef struct Node {
  double key;
  struct Node *left, *right;
} Node;

static Node *node(double key) {
  static Node all[1001], *next = all;
  next->key = key;
  return next++;
}

static Node *splay(Node *current, double key) {
  Node dummy = {0}, *left = &dummy, *right = &dummy, *up;
  for (;;) {
    if (key < current->key) {
      if (!current->left) break;
      if (key < current->left->key) {
        up = current->left, current->left = up->right, up->right = current, current = up;
        if (!current->left) break;
      }
      right->left = current, right = current, current = current->left;
    } else if (key > current->key) {
      if (!current->right) break;
      if (key > current->right->key) {
        up = current->right, current->right = up->left, up->left = current, current = up;
        if (!current->right) break;
      }
      left->right = current, left = current, current = current->right;
    } else break;
  }
  left->right = current->left, right->left = current->right;
  current->left = dummy.right, current->right = dummy.left;
  return current;
}

int main(int count, char **args) {
  long x = 7, rounds = atol(args[1]);
  double sum = 0;
  Node *root = node(0.5);
  for (int i = 0; i < 1000; i++) {
    x = (x * 1103 + 12345) % 65536;
    double key = x / 65536.0;
    root = splay(root, key);
    Node *new = node(key);
    if (key > root->key) new->left = root, new->right = root->right, root->right = 0;
    else new->right = root, new->left = root->left, root->left = 0;
    root = new;
  }
  for (long i = 0; i < rounds; i++) {
    x = (x * 1103 + 12345) % 65536;
    root = splay(root, x / 65536.0);
    sum += root->key;
  }
  printf("%.0f\n", __builtin_floor(sum));
}
