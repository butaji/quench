// launch FD COMMAND ARGS..: runs it without its output and prints exit status, nanoseconds and peak memory. A Python parent would count its own memory for the child.
#include <stdlib.h>
#include <stdio.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
int main(int count, char **args) {
    struct timespec a, b;
    struct rusage use;
    int status;
    if (count < 3) return 2;
    int output = atoi(args[1]);
    clock_gettime(CLOCK_MONOTONIC, &a);
    pid_t child = vfork();
    if (child == 0) {
        if (dup2(output, 1) < 0) _exit(126);
        execvp(args[2], args + 2);
        _exit(127);
    }
    if (child < 0 || wait4(child, &status, 0, &use) < 0) return 2;
    clock_gettime(CLOCK_MONOTONIC, &b);
    printf("%d %lld %ld\n", status, (b.tv_sec - a.tv_sec) * 1000000000LL + b.tv_nsec - a.tv_nsec, use.ru_maxrss);
}
