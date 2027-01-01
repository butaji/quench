// peak PROGRAM ARGUMENT ..: runs it and prints its largest resident memory in KB, as the system has it when it ends.
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/ptrace.h>
#include <sys/wait.h>
#include <unistd.h>

int main(int count, char **args) {
    pid_t child = fork();
    if (!child) {
        int none = open("/dev/null", O_WRONLY);
        dup2(none, 1);
        ptrace(PTRACE_TRACEME, 0, 0, 0);
        execv(args[1], args + 1);
        _exit(127);
    }
    int status, kilobytes = 0;
    waitpid(child, &status, 0);
    ptrace(PTRACE_SETOPTIONS, child, 0, PTRACE_O_TRACEEXIT);
    ptrace(PTRACE_CONT, child, 0, 0);
    while (waitpid(child, &status, 0) > 0 && WIFSTOPPED(status)) {
        int signal = WSTOPSIG(status);
        if (status >> 8 == (SIGTRAP | PTRACE_EVENT_EXIT << 8)) {
            char name[64], line[256];
            snprintf(name, sizeof name, "/proc/%d/status", child);
            FILE *file = fopen(name, "r");
            while (file && fgets(line, sizeof line, file)) sscanf(line, "VmHWM: %d", &kilobytes);
            if (file) fclose(file);
            signal = 0;
        }
        ptrace(PTRACE_CONT, child, 0, signal);
    }
    printf("%d\n", kilobytes);
    return status != 0;
}
