// Json: a text read character by character, sorted by what it is. One step: one character.
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

double run(long n) {
    static char t[12000];
    char *u = "{\"ab\": 12, \"c\": [true, 3]} ";
    size_t l = strlen(u);
    for (int i = 0; i < 10000; i++) t[i] = u[i % l];
    long s = 0;
    for (long r = 0; r < n; r++)
        for (long i = 0; i < 10000; i++) {
            char c = t[i];
            if (c == ' ' || c == '\n')
                ;
            else if (c >= '0' && c <= '9')
                s++;
            else if (c == '{' || c == '[')
                s += 2;
        }
    return s;
}

int main(int c, char **v) { printf("%.0f\n", floor(run(atol(v[1])))); }
