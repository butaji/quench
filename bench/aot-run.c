#define _GNU_SOURCE
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <unistd.h>
#include <fcntl.h>
#include <time.h>
#include <sys/wait.h>
#include <sys/resource.h>
#ifdef __APPLE__
#include <spawn.h>
extern char **environ;
#endif

/* m N cmd...: min/median wall us, user+sys us, peak rss KB, exit status; stdout of child to /dev/null */
static int c(const void *a, const void *b) {
    double x = *(const double *)a, y = *(const double *)b;
    return x < y ? -1 : x > y;
}

static int wait_child(pid_t p, int *st, struct rusage *r) {
    pid_t got;
    do { got = wait4(p, st, 0, r); } while (got < 0 && errno == EINTR);
    return got == p ? 0 : -1;
}

int main(int ac, char **av) {
    char *end;
    long runs;
    double *times;
    long rss = 1L << 30;
    double cpu = 1e18;
    int st = 0, nullfd;

    if (ac < 3) { fprintf(stderr, "usage: %s N CMD [ARG...]\n", av[0]); return 2; }
    errno = 0;
    runs = strtol(av[1], &end, 10);
    if (errno || *end || runs < 1 || (unsigned long)runs > SIZE_MAX / sizeof(*times)) {
        fprintf(stderr, "%s: invalid run count: %s\n", av[0], av[1]); return 2;
    }
    times = malloc((size_t)runs * sizeof(*times));
    if (!times) { perror("malloc"); return 2; }
    nullfd = open("/dev/null", O_WRONLY);
    if (nullfd < 0) { perror("open /dev/null"); free(times); return 2; }

    for (long i = 0; i < runs; i++) {
        struct timespec a, b;
        struct rusage r;
        pid_t p;
        if (clock_gettime(CLOCK_MONOTONIC, &a) < 0) { perror("clock_gettime"); close(nullfd); free(times); return 2; }
#ifdef __APPLE__
        posix_spawn_file_actions_t actions;
        int e = posix_spawn_file_actions_init(&actions);
        if (e) { errno = e; perror("posix_spawn_file_actions_init"); close(nullfd); free(times); return 2; }
        if (!e) e = posix_spawn_file_actions_adddup2(&actions, nullfd, STDOUT_FILENO);
        if (!e) e = posix_spawn_file_actions_addclose(&actions, nullfd);
        if (!e) e = posix_spawn(&p, av[2], &actions, NULL, av + 2, environ);
        posix_spawn_file_actions_destroy(&actions);
        if (e) { errno = e; perror("posix_spawn"); close(nullfd); free(times); return 2; }
#else
        p = vfork();
        if (p == 0) {
            dup2(nullfd, STDOUT_FILENO);
            close(nullfd);
            execv(av[2], av + 2);
            _exit(127);
        }
        if (p < 0) { perror("vfork"); close(nullfd); free(times); return 2; }
#endif
        if (wait_child(p, &st, &r) < 0) { perror("wait4"); close(nullfd); free(times); return 2; }
        if (clock_gettime(CLOCK_MONOTONIC, &b) < 0) { perror("clock_gettime"); close(nullfd); free(times); return 2; }
        times[i] = (b.tv_sec - a.tv_sec) * 1e6 + (b.tv_nsec - a.tv_nsec) / 1e3;
#ifdef __APPLE__
        long child_rss_kb = r.ru_maxrss / 1024;
#else
        long child_rss_kb = r.ru_maxrss;
#endif
        if (child_rss_kb < rss) rss = child_rss_kb;
        double u = r.ru_utime.tv_sec * 1e6 + r.ru_utime.tv_usec + r.ru_stime.tv_sec * 1e6 + r.ru_stime.tv_usec;
        if (u < cpu) cpu = u;
    }
    close(nullfd);
    qsort(times, (size_t)runs, sizeof(*times), c);
    printf("min %10.0f us  med %10.0f us  cpu %10.0f us  rss %7ld KB  st %d\n", times[0], times[runs / 2], cpu, rss, st);
    free(times);
    return 0;
}
