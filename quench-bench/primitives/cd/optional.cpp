#include <cstdio>
#include <optional>

struct Array { int n; };
struct Vector { std::optional<Array> storage; int first, last; };

static void visit(Vector& v) {
    if (!v.storage) {
        v.storage=Array{10};
    } else if (v.last>v.storage->n) {
        v.storage=Array{v.storage->n*2};
    }
    ++v.last;
}

int main(int argc, char**) {
    Vector v{std::nullopt,1,1};
    if (argc>1) v.storage=Array{6};
    for (int i=1; i<=13; ++i) visit(v);
    std::printf("%d\n",v.storage->n+v.last-v.first);
}
