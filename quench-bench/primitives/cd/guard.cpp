#include <cstdio>
int main(int argc, char**) {
    int limit{argc>2 ? 999998 : 1000003};
    int n=argc>1 ? 2000000:0;
    int total=0;
    for(int i=1;i<=n;++i) {
        if(i < limit) total ^= i;
    }
    std::printf("%d\n",total);
}
