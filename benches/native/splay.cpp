/*
 * Copyright 2009 the V8 project authors. All rights reserved.
 * C++17 workload adaptation of V8 7.0.276.38 benchmarks/splay.js.
 *
 * Redistribution and use in source and binary forms, with or without
 * modification, are permitted provided that the following conditions are
 * met:
 *
 *     * Redistributions of source code must retain the above copyright
 *       notice, this list of conditions and the following disclaimer.
 *     * Redistributions in binary form must reproduce the above copyright
 *       notice, this list of conditions and the following disclaimer in the
 *       documentation and/or other materials provided with the distribution.
 *     * Neither the name of Google Inc. nor the names of its contributors may
 *       be used to endorse or promote products derived from this software
 *       without specific prior written permission.
 *
 * THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
 * "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED
 * TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR
 * PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR
 * CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL,
 * EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO,
 * PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS;
 * OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
 * WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR
 * OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF
 * ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
 */
#include <array>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <memory_resource>
#include <new>
#include <string>
#include <vector>

#include "js-number-string.hpp"

namespace {
constexpr int tree_size = 8000;
constexpr int modifications = 80;
constexpr int payload_depth = 5;

#ifdef SPLAY_POOL
std::pmr::memory_resource *active_resource = nullptr;
#endif

template <typename T, typename... Args>
T *make_object(Args &&...args) {
#ifdef SPLAY_POOL
    void *memory = active_resource->allocate(sizeof(T), alignof(T));
    return ::new (memory) T{static_cast<Args &&>(args)...};
#else
    return new T{static_cast<Args &&>(args)...};
#endif
}

char *make_text(std::size_t size) {
#ifdef SPLAY_POOL
    return static_cast<char *>(active_resource->allocate(size, alignof(char)));
#else
    return new char[size];
#endif
}

uint32_t seed = 49734321;
double generate_key() {
    seed = (seed + 0x7ed55d16u) + (seed << 12);
    seed = (seed ^ 0xc761c23cu) ^ (seed >> 19);
    seed = (seed + 0x165667b1u) + (seed << 5);
    seed = (seed + 0xd3a2646cu) ^ (seed << 9);
    seed = (seed + 0xfd7046c5u) + (seed << 3);
    seed = (seed ^ 0xb55a4f09u) ^ (seed >> 16);
    return static_cast<double>(seed & 0x0fffffffu) / 268435456.0;
}

struct PayloadLeaf {
    std::array<int, 10> array{};
    char *text = nullptr;
    std::size_t text_size = 0;
};
struct PayloadNode { void *first = nullptr; void *second = nullptr; };

PayloadNode *make_payload(int depth, const std::string &tag) {
    auto *node = make_object<PayloadNode>();
    if (depth == 0) {
        auto *leaf = make_object<PayloadLeaf>();
        for (int i = 0; i < 10; ++i) leaf->array[static_cast<std::size_t>(i)] = i;
        const std::string text = "String for key " + tag + " in leaf node";
        leaf->text = make_text(text.size() + 1);
        leaf->text_size = text.size();
        std::memcpy(leaf->text, text.c_str(), text.size() + 1);
        node->first = leaf;
    } else {
        node->first = make_payload(depth - 1, tag);
        node->second = make_payload(depth - 1, tag);
    }
    return node;
}

#ifdef SPLAY_VERIFY
bool check_payload(const PayloadNode *node, int depth, const std::string &expected) {
    if (node == nullptr || node->first == nullptr) return false;
    if (depth == 0) {
        if (node->second != nullptr) return false;
        const auto *leaf = static_cast<const PayloadLeaf *>(node->first);
        if (leaf->text_size != expected.size() || std::memcmp(leaf->text, expected.data(), expected.size()) != 0) return false;
        for (int i = 0; i < 10; ++i) if (leaf->array[static_cast<std::size_t>(i)] != i) return false;
        return true;
    }
    return node->second != nullptr && check_payload(static_cast<const PayloadNode *>(node->first), depth - 1, expected) &&
           check_payload(static_cast<const PayloadNode *>(node->second), depth - 1, expected);
}
#endif

void destroy_payload(PayloadNode *node, int depth) {
#ifdef SPLAY_POOL
    (void)node;
    (void)depth;
#else
    if (node == nullptr) return;
    if (depth == 0) {
        auto *leaf = static_cast<PayloadLeaf *>(node->first);
        delete[] leaf->text;
        delete leaf;
    } else {
        destroy_payload(static_cast<PayloadNode *>(node->first), depth - 1);
        destroy_payload(static_cast<PayloadNode *>(node->second), depth - 1);
    }
    delete node;
#endif
}

struct Node {
    double key;
    PayloadNode *value;
    Node *left;
    Node *right;
};

struct SplayTree {
    Node *root = nullptr;
    bool empty() const { return root == nullptr; }

    void splay(double key) {
        if (empty()) return;
        // V8 allocates one dummy node for each splay. Keep that allocation
        // instead of replacing it with a stack sentinel.
        Node *dummy = make_object<Node>(0.0, nullptr, nullptr, nullptr);
        Node *left = dummy;
        Node *right = dummy;
        Node *current = root;
        for (;;) {
            if (key < current->key) {
                if (current->left == nullptr) break;
                if (key < current->left->key) {
                    Node *tmp = current->left;
                    current->left = tmp->right;
                    tmp->right = current;
                    current = tmp;
                    if (current->left == nullptr) break;
                }
                right->left = current;
                right = current;
                current = current->left;
            } else if (key > current->key) {
                if (current->right == nullptr) break;
                if (key > current->right->key) {
                    Node *tmp = current->right;
                    current->right = tmp->left;
                    tmp->left = current;
                    current = tmp;
                    if (current->right == nullptr) break;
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
        current->left = dummy->right;
        current->right = dummy->left;
        root = current;
#ifndef SPLAY_POOL
        delete dummy;
#endif
    }

    Node *find(double key) {
        if (empty()) return nullptr;
        splay(key);
        return root->key == key ? root : nullptr;
    }

    void insert(double key, PayloadNode *value) {
        if (empty()) {
            root = make_object<Node>(key, value, nullptr, nullptr);
            return;
        }
        splay(key);
        if (root->key == key) return;
        auto *node = make_object<Node>(key, value, nullptr, nullptr);
        if (key > root->key) {
            node->left = root;
            node->right = root->right;
            root->right = nullptr;
        } else {
            node->right = root;
            node->left = root->left;
            root->left = nullptr;
        }
        root = node;
    }

    Node *find_max(Node *start) const {
        if (empty()) return nullptr;
        Node *current = start == nullptr ? root : start;
        while (current->right != nullptr) current = current->right;
        return current;
    }

    Node *find_greatest_less_than(double key) {
        if (empty()) return nullptr;
        splay(key);
        if (root->key < key) return root;
        return root->left == nullptr ? nullptr : find_max(root->left);
    }

    Node *remove(double key) {
        if (empty()) return nullptr;
        splay(key);
        if (root->key != key) return nullptr;
        Node *removed = root;
        if (root->left == nullptr) {
            root = root->right;
        } else {
            Node *right = root->right;
            root = root->left;
            splay(key);
            root->right = right;
        }
        removed->left = nullptr;
        removed->right = nullptr;
        return removed;
    }
};

double insert_new_node(SplayTree &tree) {
    double key;
    do {
        key = generate_key();
    } while (tree.find(key) != nullptr);
    tree.insert(key, make_payload(payload_depth, js_number::text(key)));
    return key;
}

void traverse(Node *node, std::vector<Node *> &ordered) {
    if (node == nullptr) return;
    traverse(node->left, ordered);
    ordered.push_back(node);
    traverse(node->right, ordered);
}

#ifdef SPLAY_VERIFY
void destroy_tree(Node *node) {
#ifdef SPLAY_POOL
    (void)node;
#else
    if (node == nullptr) return;
    destroy_tree(node->left);
    destroy_tree(node->right);
    destroy_payload(node->value, payload_depth);
    delete node;
#endif
}
#endif

bool run_splay() {
    seed = 49734321;
#ifdef SPLAY_POOL
    std::pmr::monotonic_buffer_resource arena;
    active_resource = &arena;
#endif
    SplayTree tree;
    for (int i = 0; i < tree_size; ++i) insert_new_node(tree);
    for (int i = 0; i < modifications; ++i) {
        const double key = insert_new_node(tree);
        Node *greatest = tree.find_greatest_less_than(key);
        Node *removed = tree.remove(greatest == nullptr ? key : greatest->key);
        if (removed == nullptr) return false;
        destroy_payload(removed->value, payload_depth);
#ifndef SPLAY_POOL
        delete removed;
#endif
    }
    std::vector<Node *> ordered;
    ordered.reserve(tree_size);
    traverse(tree.root, ordered);
    if (ordered.size() != static_cast<std::size_t>(tree_size)) return false;
    for (std::size_t i = 0; i < ordered.size(); ++i) {
        if (i != 0 && ordered[i - 1]->key >= ordered[i]->key) return false;
#ifdef SPLAY_VERIFY
        const std::string expected = "String for key " + js_number::text(ordered[i]->key) + " in leaf node";
        if (!check_payload(ordered[i]->value, payload_depth, expected)) return false;
#endif
    }
#ifdef SPLAY_VERIFY
    destroy_tree(tree.root);
    tree.root = nullptr;
#else
    // The original workload keeps payloads reachable through the live tree.
    // The opaque memory input prevents the optimizer from dropping them.
    asm volatile("" : : "r"(tree.root) : "memory");
#endif
    return true;
}
} // namespace

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    if (std::strcmp(argv[1], "0") == 0) return 0;
    if (std::strcmp(argv[1], "1") == 0) {
        if (!run_splay()) {
            std::fputs("Splay invariant mismatch\n", stderr);
            return 1;
        }
        std::puts("Splay 1");
        return 0;
    }
    return 2;
}
