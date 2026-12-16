#include <cstdio>

struct Vector {
    int first_idx;
    int last_idx;
    static Vector make() {
        int sum = 0;
        for (int i = 1; i <= 3; ++i) sum += i;
        Vector obj{1, sum};
        return obj;
    }
};

int main(int argc, char**) {
    const int n = argc > 2 ? 9 : (argc > 1 ? 18000 : 0);
    const Vector v = Vector::make();
    std::printf("%d\n", v.first_idx + n);
}
