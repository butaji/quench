#include <arpa/inet.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>
#include <unistd.h>

typedef struct {
    int port;
    int conns;
    int seconds;
    const char *req;
    size_t req_len;
    volatile int stop;
    uint64_t ok;
    uint64_t err;
} Worker;

static double now_sec(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (double)ts.tv_sec + (double)ts.tv_nsec * 1e-9;
}

static int connect_one(int port) {
    int fd = socket(AF_INET, SOCK_STREAM, 0);
    if (fd < 0) return -1;
    int one = 1;
    setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof(one));
    struct sockaddr_in addr;
    memset(&addr, 0, sizeof(addr));
    addr.sin_family = AF_INET;
    addr.sin_port = htons((uint16_t)port);
    addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    if (connect(fd, (struct sockaddr *)&addr, sizeof(addr)) < 0) {
        close(fd);
        return -1;
    }
    return fd;
}

static int read_response(int fd, char *buf, size_t cap) {
    size_t have = 0;
    int hdr_end = -1;
    long content_len = -1;
    for (;;) {
        ssize_t n = recv(fd, buf + have, cap - have - 1, 0);
        if (n <= 0) return -1;
        have += (size_t)n;
        buf[have] = '\0';
        if (hdr_end < 0) {
            char *p = strstr(buf, "\r\n\r\n");
            if (p) {
                hdr_end = (int)(p - buf) + 4;
                char *cl = strcasestr(buf, "\r\nContent-Length:");
                if (cl && cl < p) {
                    content_len = strtol(cl + 17, NULL, 10);
                } else {
                    content_len = 0;
                }
            }
        }
        if (hdr_end >= 0 && content_len >= 0 && (long)(have - (size_t)hdr_end) >= content_len) {
            return strncmp(buf, "HTTP/1.1 200", 12) == 0 ? 1 : 0;
        }
        if (have >= cap - 1) return 0;
    }
}

static void *worker_fn(void *arg) {
    Worker *w = (Worker *)arg;
    int n = w->conns;
    int *fds = (int *)malloc(sizeof(int) * (size_t)n);
    char *buf = (char *)malloc(262144);
    for (int i = 0; i < n; i++) fds[i] = connect_one(w->port);
    while (!w->stop) {
        for (int i = 0; i < n && !w->stop; i++) {
            if (fds[i] < 0) {
                fds[i] = connect_one(w->port);
                if (fds[i] < 0) { w->err++; continue; }
            }
            if (send(fds[i], w->req, w->req_len, 0) != (ssize_t)w->req_len) {
                close(fds[i]);
                fds[i] = -1;
                w->err++;
                continue;
            }
            int r = read_response(fds[i], buf, 262144);
            if (r == 1) w->ok++;
            else if (r == 0) w->err++;
            else {
                close(fds[i]);
                fds[i] = -1;
                w->err++;
            }
        }
    }
    for (int i = 0; i < n; i++) if (fds[i] >= 0) close(fds[i]);
    free(fds);
    free(buf);
    return NULL;
}

int main(int argc, char **argv) {
    if (argc < 5) {
        fprintf(stderr, "usage: loadgen PORT PATH THREADS CONNS SECONDS\n");
        return 2;
    }
    int port = atoi(argv[1]);
    const char *path = argv[2];
    int threads = atoi(argv[3]);
    int total_conns = atoi(argv[4]);
    int seconds = argc > 5 ? atoi(argv[5]) : 2;
    if (threads < 1) threads = 1;
    if (total_conns < threads) total_conns = threads;

    char req[1024];
    int rlen = snprintf(req, sizeof(req),
                        "GET %s HTTP/1.1\r\nHost: 127.0.0.1:%d\r\nConnection: keep-alive\r\n\r\n",
                        path, port);
    Worker *ws = (Worker *)calloc((size_t)threads, sizeof(Worker));
    pthread_t *ts = (pthread_t *)calloc((size_t)threads, sizeof(pthread_t));
    int base = total_conns / threads, rem = total_conns % threads;
    double t0 = now_sec();
    for (int i = 0; i < threads; i++) {
        ws[i].port = port;
        ws[i].conns = base + (i < rem ? 1 : 0);
        ws[i].seconds = seconds;
        ws[i].req = req;
        ws[i].req_len = (size_t)rlen;
        pthread_create(&ts[i], NULL, worker_fn, &ws[i]);
    }
    struct timespec sl = { seconds, 0 };
    nanosleep(&sl, NULL);
    for (int i = 0; i < threads; i++) ws[i].stop = 1;
    for (int i = 0; i < threads; i++) pthread_join(ts[i], NULL);
    double dt = now_sec() - t0;
    uint64_t ok = 0, err = 0;
    for (int i = 0; i < threads; i++) { ok += ws[i].ok; err += ws[i].err; }
    printf("Requests/sec: %.2f ok=%llu err=%llu dt=%.3f\n", (double)ok / dt,
           (unsigned long long)ok, (unsigned long long)err, dt);
    free(ws);
    free(ts);
    return err > 0 && ok == 0 ? 1 : 0;
}
