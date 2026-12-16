#include <cstdio>

struct Receiver { int limit; };
template<class F> static int each(F f, int x) { return f(x); }
template<class F> static int visit(F f, int x) { return f(x); }

static int inner(const Receiver& self, int x) {
    return each([&self](int i) { return self.limit+i; }, x);
}

static int handle(const Receiver& self, int x) {
    int a=visit([&self](int i) { return self.limit-i; }, x);
    int b=inner(self,x);
    return a+b;
}

static int value(int i) { return i+1; }

static int run_round(int n) {
    Receiver receiver{n};
    int total=0;
    for (int i=1; i<=3; ++i) total+=handle(receiver,value(i));
    return total;
}

int main(int argc, char**) {
    int total=0;
    for (int n=1; n<=(argc>2 ? (argc>3 ? 18000 : 0) : (argc>1 ? 9 : 3)); ++n) total+=run_round(n);
    std::printf("%d\n",total);
}
