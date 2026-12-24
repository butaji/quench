/* launch N OUT CMD... : runs CMD N times. Prints per run: wall us, user+sys us, peak RSS KB, exit status, processes.
   CPU time and memory count every process CMD leaves behind too: the peaks are added up, which is the most they can have held together.
   A small C parent: a child's ru_maxrss starts at the size of the process that forked it. */
#define _GNU_SOURCE
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
int main(int argc, char **argv) {
    if (argc < 4) return 2;
    prctl(PR_SET_CHILD_SUBREAPER, 1);
    for (int n = atoi(argv[1]); n > 0; n--) {
        struct timespec a, b; struct rusage u; int st;
        clock_gettime(CLOCK_MONOTONIC, &a);
        pid_t p = vfork();
        if (p == 0) {
            int o = open(argv[2], O_WRONLY | O_CREAT | O_TRUNC, 0644), e = open("/dev/null", O_WRONLY);
            dup2(o, 1); dup2(e, 2);
            execvp(argv[3], argv + 3); _exit(127);
        }
        wait4(p, &st, 0, &u);
        clock_gettime(CLOCK_MONOTONIC, &b);
        long cpu = 0, rss = 0; int many = 0;
        do {
            cpu += (u.ru_utime.tv_sec + u.ru_stime.tv_sec) * 1000000L + u.ru_utime.tv_usec + u.ru_stime.tv_usec;
            rss += u.ru_maxrss; many++;
        } while (wait4(-1, 0, 0, &u) > 0);
        printf("%ld %ld %ld %d %d\n", (b.tv_sec - a.tv_sec) * 1000000 + (b.tv_nsec - a.tv_nsec) / 1000, cpu, rss, st, many);
    }
    return 0;
}
