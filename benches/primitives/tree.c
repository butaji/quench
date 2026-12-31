#include <stdio.h>
#include <stdlib.h>

typedef struct Node {
    int key;
    struct Node *left;
    struct Node *right;
} Node;

static const int order[31] = {
    16, 8, 24, 4, 12, 20, 28, 2, 6, 10, 14, 18, 22, 26, 30,
    1, 3, 5, 7, 9, 11, 13, 15, 17, 19, 21, 23, 25, 27, 29, 0
};

static void insert(Node *root, Node *node) {
    Node *at = root;
    for (;;) {
        Node **next = node->key < at->key ? &at->left : &at->right;
        if (*next == NULL) {
            *next = node;
            return;
        }
        at = *next;
    }
}

static Node *find(Node *root, int key) {
    Node *at = root;
    while (at != NULL && at->key != key)
        at = key < at->key ? at->left : at->right;
    return at;
}

int main(int argc, char **argv) {
    long rounds = argc > 1 ? strtol(argv[1], NULL, 10) : 0;
    long long checksum = 0;
    for (long round = 0; round < rounds; ++round) {
        Node *root = NULL;
        Node arena[31]; // All nodes die together at the end of the round.
        for (int i = 0; i < 31; ++i) {
            Node *node = &arena[i];
            node->key = (order[i] + (int)(round % 31)) % 31;
            node->left = NULL;
            node->right = NULL;
            if (root == NULL) root = node;
            else insert(root, node);
        }
        for (int i = 0; i < 64; ++i) {
            Node *node = find(root, (i * 13 + (int)(round % 41)) % 41);
            checksum += node == NULL ? -1 : node->key;
        }
    }
    printf("%lld\n", checksum);
    return 0;
}
