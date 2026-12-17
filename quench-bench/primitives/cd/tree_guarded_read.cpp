#include <cstdio>

struct Prototype { int bias; };
struct Key { int x; const Prototype* prototype; };
struct Node { const Key* key; };

static Key make(int n) {
    static constexpr Prototype proto{2};
    return {n, &proto};
}
int main(int argc, char**) {
    Key key = make(argc > 1 ? 26 : 31);
    Node node{&key};
    const Node* current = argc > 1 ? &node : nullptr;
    std::printf("%d\n", current == &node ? current->key->x : 24);
}
