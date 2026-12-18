#!/usr/bin/env python3
"""The tools' one subprocess run: argv with an optional timeout, env, cwd, stderr merged into stdout, and the peak
RSS of the run. Peak RSS is read by a small C launcher that traces the program to its exit and reads its VmHWM there,
while its memory is still mapped. Not ru_maxrss: Linux carries the forking process's resident high-water mark across
execve (a child of this Python process would report Python's ~13 MB, a child of a C launcher its ~260 KB), and on
kernels whose RSS counters are per CPU it reads a small process's peak as up to hundreds of KB low (a 96 KB image
read 0 KB). VmHWM belongs to the image execve built, sums the per-CPU counters, and is the same reading for every engine.
"""
import errno, math, os, select, subprocess, tempfile, time
from collections import namedtuple

Done = namedtuple("Done", "status out err peak seconds")  # peak: KiB, or None unless the run was measured

LAUNCHER_C = r"""
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include <sys/ptrace.h>
#include <sys/wait.h>
#ifdef RSS_RELEASE_TRACE
#include <linux/ptrace.h>
#include <sys/syscall.h>
#include <errno.h>
struct rss_sample { long rss, hwm, anon, file, shmem; };
struct syscall_desc { long nr; const char *name; int len_arg, advice_arg; };
struct pending_syscall { const struct syscall_desc *call; long advice; unsigned long addr, len;
#ifdef RSS_RELEASE_MAPS
    unsigned long ordinal;
#endif
};
static const struct syscall_desc rss_calls[] = {
    {SYS_madvise, "madvise", 1, 2}, {SYS_munmap, "munmap", 1, -1},
    {SYS_mremap, "mremap", 2, -1}, {SYS_brk, "brk", -1, -1},
#ifdef RSS_TRACE_OUTPUT_BOUNDARIES
    {SYS_write, "write", 2, -1}, {SYS_writev, "writev", 2, -1},
    {SYS_exit_group, "exit_group", -1, -1}
#endif
};
static struct rss_sample rss_sample(pid_t pid) {
    struct rss_sample s = {-1, -1, -1, -1, -1};
    char path[64], line[256];
    snprintf(path, sizeof path, "/proc/%d/status", pid);
    FILE *f = fopen(path, "r");
    while (f && fgets(line, sizeof line, f)) {
        if (!strncmp(line, "VmRSS:", 6)) sscanf(line + 6, "%ld", &s.rss);
        else if (!strncmp(line, "VmHWM:", 6)) sscanf(line + 6, "%ld", &s.hwm);
        else if (!strncmp(line, "RssAnon:", 8)) sscanf(line + 8, "%ld", &s.anon);
        else if (!strncmp(line, "RssFile:", 8)) sscanf(line + 8, "%ld", &s.file);
        else if (!strncmp(line, "RssShmem:", 9)) sscanf(line + 9, "%ld", &s.shmem);
    }
    if (f) fclose(f);
    return s;
}
#ifdef RSS_RELEASE_MAPS
struct release_mapping {
    unsigned long start, end, offset;
    unsigned long long inode;
    char permissions[5];
    long rss, anonymous;
};
static int release_map_header(const char *line, struct release_mapping *map) {
    struct release_mapping next = {.rss = -1, .anonymous = -1};
    if (sscanf(line, "%lx-%lx %4s %lx %*s %llu", &next.start, &next.end,
               next.permissions, &next.offset, &next.inode) != 5) return 0;
    *map = next;
    return 1;
}
static void release_map_metric(const char *line, struct release_mapping *map) {
    if (!strncmp(line, "Rss:", 4)) sscanf(line + 4, "%ld", &map->rss);
    else if (!strncmp(line, "Anonymous:", 10)) sscanf(line + 10, "%ld", &map->anonymous);
}
static int release_map_row(unsigned long ordinal, const struct release_mapping *map,
                           struct rss_sample status) {
    if (map->rss < 0 || map->anonymous < 0) {
        fprintf(stderr, "release-maps: incomplete smaps row in brk snapshot %lu\n", ordinal);
        return -1;
    }
    printf("brk,%lu,0x%lx,0x%lx,%s,0x%lx,%llu,%s,%ld,%ld,%ld,%ld\n", ordinal,
           map->start, map->end, map->permissions, map->offset, map->inode,
           map->inode ? "file" : "anon", map->rss, map->anonymous, status.rss, status.file);
    return 0;
}
static int release_maps_snapshot(pid_t pid, unsigned long ordinal) {
    char path[64], line[8192];
    snprintf(path, sizeof path, "/proc/%d/smaps", pid);
    FILE *f = fopen(path, "r");
    if (!f) { fprintf(stderr, "release-maps: cannot open %s\n", path); return -1; }
    struct rss_sample status = rss_sample(pid);
    if (status.rss < 0 || status.file < 0) {
        fprintf(stderr, "release-maps: incomplete /proc status sample for %d\n", pid);
        fclose(f); return -1;
    }
    struct release_mapping map;
    int have_map = 0, count = 0;
    while (fgets(line, sizeof line, f)) {
        struct release_mapping next;
        if (release_map_header(line, &next)) {
            if (have_map) {
                if (release_map_row(ordinal, &map, status)) goto failed;
                count++;
            }
            map = next; have_map = 1;
        } else if (have_map) release_map_metric(line, &map);
    }
    if (ferror(f)) { fprintf(stderr, "release-maps: failed reading %s\n", path); goto failed; }
    fclose(f);
    if (have_map && release_map_row(ordinal, &map, status)) return -1;
    count += have_map;
    if (!count) { fprintf(stderr, "release-maps: no mappings read from %s\n", path); return -1; }
    fflush(stdout);
    return 0;
failed:
    fclose(f);
    return -1;
}
#endif
static const struct syscall_desc *rss_call(long nr) {
    for (size_t i = 0; i < sizeof rss_calls / sizeof rss_calls[0]; i++)
        if (rss_calls[i].nr == nr) return &rss_calls[i];
    return NULL;
}
static int rss_row(pid_t pid, const char *event, const char *edge,
                    unsigned long addr, unsigned long len, long advice) {
    struct rss_sample s = rss_sample(pid);
    if (s.rss < 0 || s.hwm < 0 || s.anon < 0 || s.file < 0 || s.shmem < 0) {
        fprintf(stderr, "release-trace: incomplete /proc RSS sample for %d\n", pid);
        return -1;
    }
    printf("%s,%s,0x%lx,%lu,%ld,%ld,%ld,%ld,%ld,%ld\n", event, edge,
           addr, len, advice, s.rss, s.hwm, s.anon, s.file, s.shmem);
    fflush(stdout);
    return 0;
}
static int syscall_entry(pid_t pid, struct pending_syscall *p,
                         const struct ptrace_syscall_info *i) {
    const struct syscall_desc *d = rss_call(i->entry.nr);
#ifdef RSS_RELEASE_MAPS
    if (!d || d->nr != SYS_brk) return 0;
    return release_maps_snapshot(pid, ++p->ordinal);
#else
    p->call = d;
    if (!d) return 0;
    p->addr = i->entry.args[0]; p->len = 0; p->advice = -1;
    if (d->len_arg >= 0) p->len = i->entry.args[d->len_arg];
    if (d->advice_arg >= 0) p->advice = (long)i->entry.args[d->advice_arg];
    return rss_row(pid, d->name, "entry", p->addr, p->len, p->advice);
#endif
}
static int syscall_exit(pid_t pid, struct pending_syscall *p) {
#ifdef RSS_RELEASE_MAPS
    p->call = NULL;
    return 0;
#else
    const struct syscall_desc *d = p->call;
    if (!d) return 0;
    p->call = NULL;
    return rss_row(pid, d->name, "exit", p->addr, p->len, p->advice);
#endif
}
static int syscall_stop(pid_t pid, struct pending_syscall *p) {
    struct ptrace_syscall_info i;
    if (ptrace(PTRACE_GET_SYSCALL_INFO, pid, sizeof i, &i) < 0) {
        perror("release-trace: PTRACE_GET_SYSCALL_INFO"); return -1;
    }
    if (i.op == PTRACE_SYSCALL_INFO_ENTRY) return syscall_entry(pid, p, &i);
    if (i.op == PTRACE_SYSCALL_INFO_EXIT) return syscall_exit(pid, p);
    return 0;
}
static int trace_syscalls(pid_t pid, int *status) {
    struct pending_syscall p = {0};
    int rc = 125;
    if (ptrace(PTRACE_SETOPTIONS, pid, 0, PTRACE_O_TRACESYSGOOD | PTRACE_O_TRACEEXEC |
               PTRACE_O_TRACEEXIT | PTRACE_O_EXITKILL) < 0) {
        perror("release-trace: ptrace options");
        kill(pid, SIGKILL); waitpid(pid, status, 0); return 125;
    }
    if (ptrace(PTRACE_SYSCALL, pid, 0, 0) < 0) {
        perror("release-trace: ptrace syscall"); return 125;
    }
    while (waitpid(pid, status, 0) == pid) {
        if (WIFEXITED(*status)) { rc = WEXITSTATUS(*status); break; }
        if (WIFSIGNALED(*status)) { rc = 128 + WTERMSIG(*status); break; }
        if (!WIFSTOPPED(*status)) continue;
        int sig = WSTOPSIG(*status), deliver = sig;
        unsigned event = (unsigned)*status >> 16;
        if (sig == (SIGTRAP | 0x80)) {
            if (syscall_stop(pid, &p)) kill(pid, SIGKILL);
            deliver = 0;
        } else if (sig == SIGTRAP && event == PTRACE_EVENT_EXIT) {
#ifndef RSS_RELEASE_MAPS
            if (rss_row(pid, "exit", "event", 0, 0, -1)) kill(pid, SIGKILL);
#endif
            deliver = 0;
        } else if (sig == SIGTRAP && event == PTRACE_EVENT_EXEC) deliver = 0;
        if (ptrace(PTRACE_SYSCALL, pid, 0, (void *)(long)deliver) < 0 && errno != ESRCH) {
            perror("release-trace: ptrace syscall"); kill(pid, SIGKILL);
        }
    }
    if (WIFSIGNALED(*status)) rc = 128 + WTERMSIG(*status);
    return rc;
}
#endif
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
#ifdef RSS_RELEASE_TRACE
    if (argc < 3) { fprintf(stderr, "usage: rss-run PEAK PROGRAM [ARGS...]\n"); return 2; }
#endif
    pid_t pid = fork();
    if (pid == 0) {
#if defined(RSS_MAPS) || defined(RSS_RELEASE_TRACE)
        dup2(STDERR_FILENO, STDOUT_FILENO);
#endif
        ptrace(PTRACE_TRACEME, 0, 0, 0); execvp(argv[2], argv + 2); _exit(127);
    }
    int status; long kb = -1;
    if (pid < 0) { perror("rss-run: fork"); return 125; }
    if (waitpid(pid, &status, 0) != pid) { perror("rss-run: waitpid"); return 125; }
#ifdef RSS_RELEASE_TRACE
    if (WIFEXITED(status)) return WEXITSTATUS(status);
    if (WIFSIGNALED(status)) return 128 + WTERMSIG(status);
    if (!WIFSTOPPED(status)) { fprintf(stderr, "release-trace: unexpected child state\n"); return 125; }
#ifdef RSS_RELEASE_MAPS
    puts("event,ordinal,mapping_start,mapping_end,permissions,offset,inode,backing,Rss_KiB,Anonymous_KiB,VmRSS_KiB,RssFile_KiB");
#else
    puts("event,edge,address,length,advice,VmRSS_KiB,VmHWM_KiB,RssAnon_KiB,RssFile_KiB,RssShmem_KiB");
#endif
    return trace_syscalls(pid, &status);
#else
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
#endif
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


class _Process(subprocess.Popen):
    """Wait for the exit event after pipe EOF without charging a polling sleep to the guest."""

    def wait(self, timeout=None):
        if timeout is None or timeout <= 0 or not hasattr(os, "pidfd_open"):
            return super().wait(timeout)
        if self.poll() is not None:
            return self.returncode
        try:
            fd = os.pidfd_open(self.pid)
        except OSError as exc:
            if exc.errno not in (errno.ENOSYS, errno.EPERM, errno.ESRCH):
                raise
            return super().wait(timeout)
        try:
            events = select.poll()
            events.register(fd, select.POLLIN)
            if not events.poll(math.ceil(timeout * 1000)):
                return super().wait(0)
            return super().wait()
        finally:
            os.close(fd)


def sample_pair(prepare):
    """Fresh independent runs. Only the direct run supplies wall time and scores."""
    def sample(peak):
        argv, env = prepare()
        return run(argv, env=env, merge=True, peak=peak)
    return sample(False), sample(True)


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
        with _Process(command, cwd=cwd, env=env, stdout=subprocess.PIPE,
                      stderr=subprocess.STDOUT if merge else subprocess.PIPE) as child:
            try:
                out, err = child.communicate(timeout=timeout)
            except BaseException:
                child.kill()
                raise
        seconds = time.perf_counter() - began
        peak_kib = None
        if peak:
            with open(peak_file) as f:
                peak_kib = int(f.read())
    finally:
        if peak_file:
            os.unlink(peak_file)
    text = lambda raw: (raw or b"").decode(errors="replace")
    return Done(child.returncode, text(out), text(err), peak_kib, seconds)
