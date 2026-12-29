// launch COMMAND ARGS..: runs it without its output and prints exit status, nanoseconds and peak memory. A Python parent would count its own memory for the child.
#include <fcntl.h>
#include <stdio.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
int main(int count, char **args) {
    struct timespec a, b;
    struct rusage use;
    int status;
    if (count < 2) return 2;
    clock_gettime(CLOCK_MONOTONIC, &a);
    pid_t child = vfork();
    if (child == 0) {
        dup2(3, 1);
        execvp(args[1], args + 1);
        _exit(127);
    }
    wait4(child, &status, 0, &use);
    clock_gettime(CLOCK_MONOTONIC, &b);
    printf("%d %lld %ld\n", status, (b.tv_sec - a.tv_sec) * 1000000000LL + b.tv_nsec - a.tv_nsec, use.ru_maxrss);
}
