#!/bin/sh
# A native addon calls JS back, throws, and works on a thread.
set -e
Q=$(cd "$(dirname "$0")/.." && pwd)/target
D=$(mktemp -d); trap 'rm -rf "$D"' EXIT; cd "$D"
cat > addon.c <<'C'
#include <stddef.h>
typedef void *P; typedef struct { P env, done, work; int in, out; } Job; static Job job;
int napi_get_cb_info(P, P, size_t *, P *, P *, P *), napi_call_function(P, P, P, size_t, const P *, P *), napi_create_double(P, double, P *), napi_get_value_int32(P, P, int *), napi_create_string_utf8(P, const char *, size_t, P *), napi_throw_error(P, const char *, const char *), napi_create_function(P, const char *, size_t, P, P, P *), napi_set_named_property(P, P, const char *, P), napi_create_promise(P, P *, P *), napi_resolve_deferred(P, P, P), napi_create_async_work(P, P, P, P, P, P, P *), napi_queue_async_work(P, P), napi_delete_async_work(P, P);
static P twice(P env, P info) { size_t n = 1; P f, self, x, r = 0; napi_get_cb_info(env, info, &n, &f, &self, 0); napi_create_double(env, 1.5, &x); if (!napi_call_function(env, self, f, 1, &x, &r)) napi_call_function(env, self, f, 1, &r, &r); return r; }
static P fail(P env, P info) { napi_throw_error(env, "E_ADDON", "from C"); return 0; }
static void square(P env, P d) { Job *j = d; j->out = j->in * j->in; }
static void done(P env, int status, P d) { Job *j = d; P v; napi_create_double(env, j->out, &v); napi_resolve_deferred(env, j->done, v); napi_delete_async_work(env, j->work); }
static P later(P env, P info) { size_t n = 1; P x, p, name; napi_get_cb_info(env, info, &n, &x, 0, 0); napi_get_value_int32(env, x, &job.in); napi_create_promise(env, &job.done, &p); napi_create_string_utf8(env, "square", 6, &name); napi_create_async_work(env, 0, name, square, done, &job, &job.work); napi_queue_async_work(env, job.work); return p; }
P napi_register_module_v1(P env, P exports) { P f; napi_create_function(env, "twice", 5, twice, 0, &f); napi_set_named_property(env, exports, "twice", f); napi_create_function(env, "fail", 4, fail, 0, &f); napi_set_named_property(env, exports, "fail", f); napi_create_function(env, "later", 5, later, 0, &f); napi_set_named_property(env, exports, "later", f); return exports; }
C
build_addon() {
  case $(uname -s) in
    Darwin) cc -bundle -undefined dynamic_lookup -w "$1.c" -o "$1.node" ;;
    *) cc -shared -fPIC -w "$1.c" -o "$1.node" ;;
  esac
}
build_addon addon
cat > uv.c <<'C'
#include <stddef.h>
typedef void *P; static P E, F; static P mutex[8], tick[32], poll[32], req[32]; static int ends[2], seen, n;
int napi_get_uv_event_loop(P, P *), napi_get_cb_info(P, P, size_t *, P *, P *, P *), napi_create_function(P, const char *, size_t, P, P, P *), napi_create_reference(P, P, unsigned, P *), napi_get_reference_value(P, P, P *), napi_create_int32(P, int, P *), napi_call_function(P, P, P, size_t, const P *, P *), napi_open_handle_scope(P, P *), napi_close_handle_scope(P, P), pipe(int *);
int uv_async_init(P, P, P), uv_async_send(P), uv_poll_init(P, P, int), uv_poll_start(P, int, P), uv_poll_stop(P), uv_close(P, P), uv_queue_work(P, P, P, P), uv_mutex_init(P), uv_mutex_lock(P), uv_mutex_unlock(P); long write(int, const void *, size_t), read(int, void *, size_t);
static void add(int x) { uv_mutex_lock(mutex); seen += x; uv_mutex_unlock(mutex); }
static void closed(P h) { P s, f, v, r; if (++n < 2) return; napi_open_handle_scope(E, &s); napi_get_reference_value(E, F, &f); napi_create_int32(E, seen, &v); napi_call_function(E, f, f, 1, &v, &r); napi_close_handle_scope(E, s); }
static void work(P r) { add(1); uv_async_send(tick); }
static void after(P r, int status) { add(status ? 1000 : 10); }
static void ticked(P h) { add(100); uv_close(h, closed); write(ends[1], "x", 1); }
static void ready(P h, int status, int events) { char c; read(ends[0], &c, 1); add(events == 1 && !status ? 10000 : 0); uv_poll_stop(h); uv_close(h, closed); }
static P start(P env, P info) { size_t k = 1; P f, loop; E = env; napi_get_cb_info(env, info, &k, &f, 0, 0); napi_create_reference(env, f, 1, &F); napi_get_uv_event_loop(env, &loop); pipe(ends); uv_mutex_init(mutex);
  uv_async_init(loop, tick, ticked); uv_poll_init(loop, poll, ends[0]); uv_poll_start(poll, 1, ready); uv_queue_work(loop, req, work, after); return 0; }
P napi_register_module_v1(P env, P exports) { P f; napi_create_function(env, "start", 5, start, 0, &f); return f; }
C
build_addon uv
echo "require('./uv.node')((seen) => { if (seen !== 10111) throw new Error('libuv ' + seen); console.log('libuv ok'); });" > uv.js
"$Q/quench-dev" uv.js
cat > addon.js <<'J'
const a = require('./addon.node'), why = (f) => { try { return f(); } catch (e) { return e.code ?? e.message; } };
a.later(12).then((n) => { const got = [a.twice((x) => x * 2), why(a.fail), why(() => a.twice(() => { throw new Error('from JS'); })), n].join(); if (got !== '6,E_ADDON,from JS,144') throw new Error('addon ' + got); console.log('addon ok'); });
J
"$Q/quench-dev" addon.js
