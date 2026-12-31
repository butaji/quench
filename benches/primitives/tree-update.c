// CD: a red-black tree of keys. Each round puts 200 keys in, then takes them out in another order, with rotations. One step: one put or one remove.
#include <stdio.h>
#include <stdlib.h>

typedef struct Node {
    long key, value;
    struct Node *parent, *left, *right;
    int red;
} Node;

static Node pool[200], *root;
static int used;

static void rotate_left(Node *x) {
    Node *y = x->right;
    x->right = y->left;
    if (y->left) y->left->parent = x;
    y->parent = x->parent;
    if (!x->parent)
        root = y;
    else if (x == x->parent->left)
        x->parent->left = y;
    else
        x->parent->right = y;
    y->left = x;
    x->parent = y;
}

static void rotate_right(Node *y) {
    Node *x = y->left;
    y->left = x->right;
    if (x->right) x->right->parent = y;
    x->parent = y->parent;
    if (!y->parent)
        root = x;
    else if (y == y->parent->left)
        y->parent->left = x;
    else
        y->parent->right = x;
    x->right = y;
    y->parent = x;
}

static void put(long key, long value) {
    Node *y = 0, *x = root;
    while (x) {
        y = x;
        if (key < x->key)
            x = x->left;
        else if (key > x->key)
            x = x->right;
        else {
            x->value = value;
            return;
        }
    }
    Node *z = &pool[used++];
    *z = (Node){key, value, y, 0, 0, 1};
    if (!y)
        root = z;
    else if (key < y->key)
        y->left = z;
    else
        y->right = z;

    x = z;
    while (x != root && x->parent->red) {
        if (x->parent == x->parent->parent->left) {
            Node *u = x->parent->parent->right;
            if (u && u->red) {
                x->parent->red = 0;
                u->red = 0;
                x->parent->parent->red = 1;
                x = x->parent->parent;
            } else {
                if (x == x->parent->right) {
                    x = x->parent;
                    rotate_left(x);
                }
                x->parent->red = 0;
                x->parent->parent->red = 1;
                rotate_right(x->parent->parent);
            }
        } else {
            Node *u = x->parent->parent->left;
            if (u && u->red) {
                x->parent->red = 0;
                u->red = 0;
                x->parent->parent->red = 1;
                x = x->parent->parent;
            } else {
                if (x == x->parent->left) {
                    x = x->parent;
                    rotate_right(x);
                }
                x->parent->red = 0;
                x->parent->parent->red = 1;
                rotate_left(x->parent->parent);
            }
        }
    }
    root->red = 0;
}

static Node *find(long key) {
    Node *c = root;
    while (c) {
        if (key == c->key) return c;
        c = key < c->key ? c->left : c->right;
    }
    return 0;
}

static Node *minimum(Node *x) {
    while (x->left) x = x->left;
    return x;
}

static Node *successor(Node *x) {
    if (x->right) return minimum(x->right);
    Node *y = x->parent;
    while (y && x == y->right) {
        x = y;
        y = y->parent;
    }
    return y;
}

static void remove_fixup(Node *x, Node *x_parent) {
    while (x != root && (!x || !x->red)) {
        if (x == x_parent->left) {
            Node *w = x_parent->right;
            if (w->red) {
                w->red = 0;
                x_parent->red = 1;
                rotate_left(x_parent);
                w = x_parent->right;
            }
            if ((!w->left || !w->left->red) && (!w->right || !w->right->red)) {
                w->red = 1;
                x = x_parent;
                x_parent = x->parent;
            } else {
                if (!w->right || !w->right->red) {
                    w->left->red = 0;
                    w->red = 1;
                    rotate_right(w);
                    w = x_parent->right;
                }
                w->red = x_parent->red;
                x_parent->red = 0;
                if (w->right) w->right->red = 0;
                rotate_left(x_parent);
                x = root;
                x_parent = x->parent;
            }
        } else {
            Node *w = x_parent->left;
            if (w->red) {
                w->red = 0;
                x_parent->red = 1;
                rotate_right(x_parent);
                w = x_parent->left;
            }
            if ((!w->right || !w->right->red) && (!w->left || !w->left->red)) {
                w->red = 1;
                x = x_parent;
                x_parent = x->parent;
            } else {
                if (!w->left || !w->left->red) {
                    w->right->red = 0;
                    w->red = 1;
                    rotate_left(w);
                    w = x_parent->left;
                }
                w->red = x_parent->red;
                x_parent->red = 0;
                if (w->left) w->left->red = 0;
                rotate_right(x_parent);
                x = root;
                x_parent = x->parent;
            }
        }
    }
    if (x) x->red = 0;
}

static long remove_key(long key) {
    Node *z = find(key);
    if (!z) return 0;
    Node *y = (!z->left || !z->right) ? z : successor(z);
    Node *x = y->left ? y->left : y->right;
    Node *x_parent;
    if (x) {
        x->parent = y->parent;
        x_parent = x->parent;
    } else
        x_parent = y->parent;
    if (!y->parent)
        root = x;
    else if (y == y->parent->left)
        y->parent->left = x;
    else
        y->parent->right = x;

    if (y != z) {
        if (!y->red) remove_fixup(x, x_parent);
        y->parent = z->parent;
        y->red = z->red;
        y->left = z->left;
        y->right = z->right;
        if (z->left) z->left->parent = y;
        if (z->right) z->right->parent = y;
        if (z->parent) {
            if (z->parent->left == z)
                z->parent->left = y;
            else
                z->parent->right = y;
        } else
            root = y;
    } else if (!y->red)
        remove_fixup(x, x_parent);
    return z->value;
}

int main(int argc, char **argv) {
    static long keys[200];
    long sum = 0;
    for (long r = 0, n = atol(argv[1]); r < n; r++) {
        root = 0;
        used = 0;
        long x = 7;
        for (int i = 0; i < 200; i++) {
            x = (x * 1103 + 12345) % 65536;
            keys[i] = x;
            put(x, i + 1);
        }
        for (int i = 0; i < 200; i++) sum += remove_key(keys[(i * 67) % 200]);
    }
    printf("%ld\n", sum);
}
