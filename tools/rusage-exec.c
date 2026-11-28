/* rusage-exec WAIT_MS CMD...: runs CMD and prints its final hardware retired instructions and
 * cycles from proc_pid_rusage(RUSAGE_INFO_V6) on Darwin/Apple Silicon. The parent reads the
 * zombie child before waitpid, so the count is final and needs no polling. WAIT_MS must exceed
 * the command's runtime; it is the gate's fixed-work window, not a sample interval. */
#include <libproc.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/wait.h>
#include <unistd.h>
int main(int argc, char **argv) {
  if (argc < 3) return 2;
  pid_t pid = fork();
  if (pid == 0) { execvp(argv[2], argv + 2); _exit(127); }
  usleep(atoi(argv[1]) * 1000);
  struct rusage_info_v6 ri;
  int rc = proc_pid_rusage(pid, RUSAGE_INFO_V6, (rusage_info_t *)&ri);
  int st; pid_t w = waitpid(pid, &st, 0);
  if (w != pid) return 3;
  if (rc != 0) { perror("proc_pid_rusage"); return 4; }
  printf("instructions=%llu cycles=%llu status=%d\n", ri.ri_instructions, ri.ri_cycles, WIFEXITED(st) ? WEXITSTATUS(st) : -1);
  return 0;
}
