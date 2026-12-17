#include <cstdio>
struct Storage { int n; };
struct Record { int x; };
struct Owner { Storage storage; int last; };
static Storage alloc(int n) { return Storage{n}; }
static void add(Owner& v, const Record&) {
    if (v.last > v.storage.n) {
        v.storage = alloc(10);
    }
    v.last = v.last + 1;
}
int main(int argc, char**) {
    const int n = argc > 1 ? 5 : 3;
    Owner v{alloc(n), n + 1};
    const Record e{n + 17};
    add(v, e);
    add(v, e);
    add(v, e);
    add(v, e);
    add(v, e);
    add(v, e);
    add(v, e);
    add(v, e);
    std::printf("%d\n", v.last);
}
