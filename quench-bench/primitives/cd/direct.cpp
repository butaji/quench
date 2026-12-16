#include <cstdio>
struct Receiver { int limit; };
static bool test(const Receiver& receiver, int i) {
    return i < receiver.limit;
}
int main(int argc, char**) {
    Receiver receiver{argc>2 ? 999998 : 1000003};
    int n=argc>1 ? 2000000:0;
    int total=0;
    for(int i=1;i<=n;++i) {
        if(test(receiver,i)) total ^= i;
    }
    std::printf("%d\n",total);
}
