#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    const char *s = "alpha,beta,gamma,delta,epsilon,zeta,eta,theta,iota,kappa,lambda,mu,nu,xi,omicron,pi,rho,sigma,tau";
    int rounds = atoi(argv[1]), sum = 0, pos = 0;
    for (int r = 0; r < rounds; ++r) {
        const char *end = strchr(s + pos, ',');
        int next = end ? (int)(end - s) : (int)strlen(s);
        sum += (next - pos) * (r % 7 + 1);
        pos = end ? next + 1 : 0;
    }
    printf("%d\n", sum);
}
