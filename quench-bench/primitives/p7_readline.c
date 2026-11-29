/* C analogue of p7_readline.js (the scriptc readline demo): prompt, a name question, a `history`
 * command, echo of other lines, `exit`, and the completer over the same candidate list. Reads
 * stdin as lines, with the demo's `node:readline` timing: a line the interface buffered before
 * `await rl.question(...)` settled has no `'line'` listener yet and is dropped, and stdin that is
 * not a TTY records no history and never calls the completer. So `history` prints one empty line
 * and an all-at-once pipe prints the prompts and the farewell alone, exactly as Node.
 * With an argument (the gate's iteration count) it also prints the completion digest the JS
 * fixture prints. */
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define LINE_MAX_LEN 4095

static const char *const COMPLETIONS[] = {"history", "exit"};
static const char *const PREFIXES[] = {"h", "hi", "e", ""};

/* Node's completer contract: the candidates whose prefix is `line`, as `[hits, line]`. */
static int complete(const char *line, const char **hits) {
  int n = 0;
  for (size_t i = 0; i < sizeof COMPLETIONS / sizeof *COMPLETIONS; i++)
    if (strncmp(COMPLETIONS[i], line, strlen(line)) == 0) hits[n++] = COMPLETIONS[i];
  return n;
}

/* The completion digest: what the demo's completer answers for each prefix, in one line. */
static void print_completions(void) {
  const char *hits[sizeof COMPLETIONS / sizeof *COMPLETIONS];
  for (size_t i = 0; i < sizeof PREFIXES / sizeof *PREFIXES; i++) {
    int n = complete(PREFIXES[i], hits);
    printf("complete \"%s\"=%d", PREFIXES[i], n);
    for (int h = 0; h < n; h++) printf("%c%s", h ? ',' : ':', hits[h]);
    if (i + 1 < sizeof PREFIXES / sizeof *PREFIXES) printf(" ");
  }
  putchar('\n');
}

/* 1 a line, 0 none buffered yet (`nowait`), -1 end of input. As `node:readline`, a line ends
 * at '\n': a final unterminated run is not a line, so it never reaches a listener. */
static int read_line(char **line, size_t *cap, int nowait) {
  ssize_t got = getline(line, cap, stdin);
  if (got < 0) {
    if (nowait && (errno == EAGAIN || errno == EWOULDBLOCK)) { clearerr(stdin); return 0; }
    return -1;
  }
  if (got == 0 || (*line)[got - 1] != '\n') return -1;
  (*line)[--got] = '\0';
  if (got && (*line)[got - 1] == '\r') (*line)[--got] = '\0';
  return 1;
}

static void set_nowait(int nowait) {
  int mode = fcntl(STDIN_FILENO, F_GETFL);
  if (mode >= 0) fcntl(STDIN_FILENO, F_SETFL, nowait ? mode | O_NONBLOCK : mode & ~O_NONBLOCK);
}

/* The prompt after the name: drop what the interface read before the question settled, then
 * answer each line until `exit` or end of input. */
static void session(char **line, size_t *cap, const char *name) {
  set_nowait(1);
  int state;
  while ((state = read_line(line, cap, 1)) == 1) {}
  set_nowait(0);
  if (state < 0) return;
  for (;;) {
    if (read_line(line, cap, 0) < 0) return;
    if (strcmp(*line, "exit") == 0) return;
    if (strcmp(*line, "history") == 0) putchar('\n');
    else printf("you said: %s\n", *line);
    printf("%s> ", name);
    fflush(stdout);
  }
}

int main(int argc, char **argv) {
  char *line = NULL;
  size_t cap = 0;
  char name[LINE_MAX_LEN + 1] = "";

  fputs("Your name? ", stdout);
  fflush(stdout);
  if (read_line(&line, &cap, 0) < 0) return 0;
  snprintf(name, sizeof name, "%s", line);

  printf("%s> ", name);
  fflush(stdout);
  session(&line, &cap, name);
  printf("bye, %s\n", name);
  if (argc > 1) print_completions();
  free(line);
  (void)argv;
  return 0;
}
