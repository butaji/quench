#include <cstdio>

struct Node { const Node* left; int x; };

static int minimum(const Node* current) {
    while (current->left) current = current->left;
    return current->x;
}

int main(int argc, char**) {
    Node root{nullptr, 24};
    Node leaf{nullptr, 26};
    if (argc > 1) root.left = &leaf;
    std::printf("%d\n", minimum(&root));
}
