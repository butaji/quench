#!/usr/bin/env python3
"""The tools' one subprocess run: argv with an optional timeout, env, cwd, stderr merged into stdout, and the peak
RSS of the run. Peak RSS is read by a small C launcher that traces the program to its exit and reads its VmHWM there,
while its memory is still mapped. Not ru_maxrss: Linux carries the forking process's resident high-water mark across
execve (a child of this Python process would report Python's ~13 MB, a child of a C launcher its ~260 KB), and on
kernels whose RSS counters are per CPU it reads a small process's peak as up to hundreds of KB low (a 96 KB image
read 0 KB). VmHWM belongs to the image execve built, sums the per-CPU counters, and is the same reading for every engine.
"""
import os, subprocess, tempfile, time
from collections import namedtuple

Done = namedtuple("Done", "status out err peak seconds")  # peak: KiB, or None unless the run was measured

LAUNCHER_C = r"""
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include <sys/ptrace.h>
#include <sys/wait.h>
static long peak_kb(pid_t pid) {
    char path[64], line[256]; long kb = -1;
    snprintf(path, sizeof path, "/proc/%d/status", pid);
    FILE *f = fopen(path, "r");
    while (f && fgets(line, sizeof line, f)) if (!strncmp(line, "VmHWM:", 6)) sscanf(line + 6, "%ld", &kb);
    if (f) fclose(f);
    return kb;
}
#ifdef RSS_MAPS
static void copy_maps(pid_t pid) {
    char path[64], buf[8192];
    snprintf(path, sizeof path, "/proc/%d/smaps", pid);
    FILE *f = fopen(path, "r");
    if (!f) return;
    size_t n;
    while ((n = fread(buf, 1, sizeof buf, f))) fwrite(buf, 1, n, stdout);
    fclose(f);
}
#endif
int main(int argc, char **argv) {
    pid_t pid = fork();
    if (pid == 0) {
#ifdef RSS_MAPS
        dup2(STDERR_FILENO, STDOUT_FILENO);
#endif
        ptrace(PTRACE_TRACEME, 0, 0, 0); execvp(argv[2], argv + 2); _exit(127);
    }
    int status; long kb = -1;
    waitpid(pid, &status, 0);  /* the stop at execve */
    if (WIFSTOPPED(status)) {
        ptrace(PTRACE_SETOPTIONS, pid, 0, PTRACE_O_TRACEEXIT | PTRACE_O_EXITKILL);
        ptrace(PTRACE_CONT, pid, 0, 0);
        while (waitpid(pid, &status, 0) == pid && WIFSTOPPED(status)) {
            int sig = WSTOPSIG(status);
            if (status >> 8 == (SIGTRAP | (PTRACE_EVENT_EXIT << 8))) {
                kb = peak_kb(pid);
#ifdef RSS_MAPS
                copy_maps(pid);
#endif
                sig = 0;
            }
            else if (sig == SIGTRAP) sig = 0;
            ptrace(PTRACE_CONT, pid, 0, sig);
        }
    }
    FILE *f = fopen(argv[1], "w"); fprintf(f, "%ld\n", kb); fclose(f);
    return WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status);
}
"""
_launcher = None


def launcher(work):
    """Compiles the peak-RSS launcher into `work` once; run(peak=True) needs it first."""
    global _launcher
    if _launcher is None:
        source, exe = os.path.join(work, "rss-run.c"), os.path.join(work, "rss-run")
        with open(source, "w") as f:
            f.write(LAUNCHER_C)
        subprocess.run(["cc", "-O2", "-o", exe, source], check=True)
        _launcher = exe
    return _launcher


def run(argv, timeout=None, env=None, cwd=None, merge=False, peak=False):
    """One run of argv: its exit status, stdout and stderr as text (stderr joins stdout when merge), its wall
    seconds and, with peak, its peak RSS in KiB. Raises subprocess.TimeoutExpired past timeout."""
    command, peak_file = list(argv), None
    if peak:
        handle, peak_file = tempfile.mkstemp()
        os.close(handle)
        command = [_launcher, peak_file, *command]
    try:
        began = time.perf_counter()
        done = subprocess.run(command, cwd=cwd, env=env, timeout=timeout, stdout=subprocess.PIPE,
                              stderr=subprocess.STDOUT if merge else subprocess.PIPE)
        seconds = time.perf_counter() - began
        peak_kib = None
        if peak:
            with open(peak_file) as f:
                peak_kib = int(f.read())
    finally:
        if peak_file:
            os.unlink(peak_file)
    text = lambda raw: (raw or b"").decode(errors="replace")
    return Done(done.returncode, text(done.stdout), text(done.stderr), peak_kib, seconds)
