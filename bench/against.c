// Linux benchmark probe. Child stdout goes straight to the oracle check.
#define _GNU_SOURCE
#include <signal.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/ptrace.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static void fail(const char *what) {
    perror(what);
    exit(1);
}

static long long now(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t)) fail("clock_gettime");
    return t.tv_sec * 1000000000LL + t.tv_nsec;
}

// wait4 can report zero RSS for tiny images. Stop just before the kernel
// drops the address space and read the post-exec peak, even for a short run.
static long peak(pid_t pid) {
    char buf[256];
    snprintf(buf, sizeof buf, "/proc/%d/status", pid);
    FILE *status = fopen(buf, "r");
    if (!status) fail("status");
    long kib = 0;
    while (fgets(buf, sizeof buf, status))
        if (sscanf(buf, "VmHWM: %ld kB", &kib) == 1) break;
    fclose(status);
    return kib;
}

int main(int argc, char **argv) {
    if (argc != 4) return 1;
    int memory = !strcmp(argv[1], "rss");
    int status;
    pid_t pid;
    long kib = 0;
    long long start = now();
    if (!memory) {
        if (posix_spawn(&pid, argv[2], NULL, NULL, argv + 2, environ)) return 1;
    } else {
        pid = fork();
        if (pid < 0) fail("fork");
        if (pid == 0) {
            if (prctl(PR_SET_PDEATHSIG, SIGKILL)) fail("prctl");
            if (ptrace(PTRACE_TRACEME, 0, 0, 0)) fail("ptrace");
            execv(argv[2], argv + 2);
            fail("execv");
        }
        if (waitpid(pid, &status, 0) < 0 || !WIFSTOPPED(status)) return 1;
        if (ptrace(PTRACE_SETOPTIONS, pid, 0, PTRACE_O_TRACEEXIT | PTRACE_O_EXITKILL))
            fail("trace exit");
        if (ptrace(PTRACE_CONT, pid, 0, 0)) fail("continue");
        if (waitpid(pid, &status, 0) < 0 || status >> 16 != PTRACE_EVENT_EXIT) return 1;
        kib = peak(pid);
        if (ptrace(PTRACE_CONT, pid, 0, 0)) fail("exit");
    }
    if (waitpid(pid, &status, 0) < 0 || status != 0) return 1;
    fprintf(stderr, "%lld\n", memory ? kib : now() - start);
    return 0;
}
