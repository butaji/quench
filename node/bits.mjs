// Blobs (held in memory), inotify for fs.watch, stat polling for fs.watchFile, async ids and hooks, the dotenv parser, histograms, and the process members that read them.

const nop = () => {};

// blob: a handle holds its bytes, or a file's range that is read on use and fails once the file's size or mtime changes (as node's file-backed blobs do). Slices and readers are cheap copies of that.
class BlobHandle {
  constructor(src, N) { this.src = src; this.N = N; }
  bytes() {
    const { src, N } = this;
    if (src instanceof Uint8Array) return src;
    const st = N.binding('fs').stat(src.path, false, undefined, false);
    if (!st || st[8] !== src.size || st[12] !== src.mtime || st[13] !== src.mtimeNs) throw new Error('changed');
    return N.slurp(src.path).subarray(src.off, src.off + src.len);
  }
  slice(s, e) { const { src } = this; return new BlobHandle(src instanceof Uint8Array ? src.slice(s, e) : { ...src, off: src.off + s, len: e - s }, this.N); }
  getReader() { // each pull checks the source again, so a file changed between chunks fails the stream
    let pos = 0; const h = this;
    return { pull(cb) { let b; try { b = h.bytes(); } catch { return cb(-1); } if (pos >= b.length) return cb(0); const c = b.slice(pos, pos += 65536); cb(1, c.buffer); } };
  }
}
const blobs = new Map(); // object URL id -> [handle, length, type]
const blob = (N) => ({
  createBlob(sources) {
    return new BlobHandle(N.join(sources.map((s) => s instanceof BlobHandle ? s.bytes() : N.u8(s))), N);
  },
  createBlobFromFilePath(path) {
    const st = N.binding('fs').stat(path, false, undefined, false);
    return st ? [new BlobHandle({ path, size: st[8], mtime: st[12], mtimeNs: st[13], off: 0, len: st[8] }, N), st[8]] : undefined;
  },
  concat: (list) => N.join(list.map(N.u8)).buffer,
  storeDataObject(id, handle, size, type) { blobs.set(String(id), [handle, size, type]); },
  getDataObject: (id) => blobs.get(String(id)),
  revokeObjectURL(url) { const m = /^blob:nodedata:(.+)$/.exec(String(url)); if (m) blobs.delete(m[1]); },
});

// fs_event_wrap: inotify with libuv's mask. One event per inotify record: 'rename' wins over 'change', as in node's FSEventWrap::OnEvent.
const fsEvent = (N, C = N.C) => class FSEvent {
  fd = 0; refed = true;
  get initialized() { return this.fd > 0; }
  start(path, persistent, recursive, encoding) {
    if (N.MAC) return -C.ENOSYS;
    const WATCH = C.IN_ATTRIB | C.IN_CREATE | C.IN_MODIFY | C.IN_DELETE | C.IN_DELETE_SELF | C.IN_MOVE_SELF | C.IN_MOVED_FROM | C.IN_MOVED_TO;
    const fd = N.sys('inotify_init1', C.O_NONBLOCK | C.O_CLOEXEC);
    if (fd < 0) return fd;
    const w = N.sys('inotify_add_watch', fd, path, WATCH);
    if (w < 0) { N.sys('close', fd); return w; }
    this.fd = fd; this.refed = persistent !== false;
    const buf = new Uint8Array(4096), dv = new DataView(buf.buffer), base = N.enc(N.require('path').basename(path));
    // The name as the caller's encoding wants it: a Buffer, another encoding's string, or UTF-8.
    const name = (b) => encoding === 'buffer' ? N.require('buffer').Buffer.from(b) : encoding && !/^utf-?8$/i.test(encoding) ? N.require('buffer').Buffer.from(b).toString(encoding) : N.dec(b);
    N.watch(fd, C.POLLIN, () => {
      for (let o = 0, n = N.sys('read', fd, buf, buf.length); o < n && this.fd;) {
        const mask = dv.getUint32(o + 4, true), len = dv.getUint32(o + 12, true), at = o + 16;
        let e = at; while (e < at + len && buf[e]) e++;
        this.onchange(0, mask & ~(C.IN_ATTRIB | C.IN_MODIFY) ? 'rename' : 'change', name(len ? buf.slice(at, e) : base)); // no name: the watched path's own
        o = at + len;
      }
    }, this);
    return 0;
  }
  close() { if (this.fd) { N.watch(this.fd, 0); N.sys('close', this.fd); this.fd = 0; } }
  ref() { this.refed = true; }
  unref() { this.refed = false; }
  hasRef() { return this.refed; }
  getAsyncId() { return 0; }
};

// StatWatcher: fs.watchFile polls stat on a timer, as libuv's fs_poll does. An error is reported when its code changes; a good stat is reported when it differs from the last good one (atime, nlink and blocks do not count). stats is the new 18 fields then the old 18.
const ZERO = new Array(18).fill(0), SAME = [0, 1, 3, 4, 7, 8, 12, 13, 14, 15, 16, 17];
const statWatcher = (N) => class StatWatcher {
  constructor(big) { this.big = big; this.refed = true; this.busy = 0; this.prev = ZERO; }
  start(path, interval) {
    this.path = path;
    N.later(() => this.poll()); // libuv's first stat is at once, on the loop
    this.t = N.require('timers').setInterval(() => this.poll(), interval);
    if (!this.refed) this.t.unref();
    return 0;
  }
  fire(status, cur, prev) { this.onchange(status, (this.big ? BigInt64Array : Float64Array).from([...cur, ...prev], this.big ? (x) => BigInt(Math.trunc(x)) : undefined)); }
  poll() {
    if (this.closed) return;
    let s, err = 0;
    try { s = N.binding('fs').stat(this.path, false, undefined, false); } catch (e) { err = e.errno ?? -N.C.ENOENT; }
    if (!s && !err) err = -N.C.ENOENT;
    if (err) { if (this.busy !== err) { this.busy = err; this.fire(err, ZERO, this.prev); } return; }
    const s18 = Array.from(s).slice(0, 18);
    if (this.busy !== 0 && (this.busy < 0 || SAME.some((i) => s18[i] !== this.prev[i]))) this.fire(0, s18, this.prev);
    this.prev = s18; this.busy = 1;
  }
  close() { this.closed = true; if (this.t) { clearInterval(this.t); this.t = undefined; } }
  ref() { this.refed = true; this.t?.ref(); }
  unref() { this.refed = false; this.t?.unref(); }
  hasRef() { return this.refed; }
  getAsyncId() { return 0; }
};

// Open handles, watched or idle: a handle joins at its N.watch (asyncWrap installs that) and leaves at the N.watch(fd, 0) without a handle that closes its fd.
const openHandles = new Set();
const activeHandles = () => [...openHandles].filter((h) => h.refed !== false);

// async_wrap: the state Node's lib/internal/async_hooks.js reads and writes. Ids and stack are plain arrays; a full stack grows. Destroy ids are emitted on the next turn. Promise hooks and GC-driven destroy are not done.
const asyncWrap = (N) => {
  const f = new Uint32Array(9), id = new Float64Array([1, 0, 1, -1]), res = []; // async_hook_fields, async_id_fields, execution_async_resources
  let hooks, queue = [];
  const watch = N.watch;
  N.hooked = (f, req) => { if (!req || !hooks || !o.async_hook_fields[o.constants.kInit]) return; const h = N.require('internal/async_hooks'), a = h.newAsyncId(), t = h.getDefaultTriggerAsyncId(); h.emitInit(a, (req.constructor.name || 'job').toUpperCase(), t, req); return (...v) => { h.emitBefore(a, t, req); const r = f(...v); h.emitAfter(a); return r; }; };
  N.watch = (fd, ev, cb, h) => { if (h && fd >= 0) openHandles.add(h); else if (!ev) for (const x of openHandles) if (x.fd === fd) openHandles.delete(x); return watch(fd, ev, cb, h); };
  const o = {
    async_hook_fields: f, async_id_fields: id, async_ids_stack: new Float64Array(32), execution_async_resources: res,
    constants: N.K.pick(['kInit', 'kBefore', 'kAfter', 'kDestroy', 'kPromiseResolve', 'kTotals', 'kCheck', 'kStackLength', 'kUsesExecutionAsyncResource', 'kExecutionAsyncId', 'kTriggerAsyncId', 'kAsyncIdCounter', 'kDefaultTriggerAsyncId']),
    Providers: N.K.providers,
    setupHooks(h) { hooks = h; }, setCallbackTrampoline: nop, registerDestroyHook: nop, setPromiseHooks: nop,
    pushAsyncContext(a, t) {
      const k = f[7];
      if (2 * k + 2 > o.async_ids_stack.length) { const g = new Float64Array(o.async_ids_stack.length * 2); g.set(o.async_ids_stack); o.async_ids_stack = g; }
      o.async_ids_stack[2 * k] = id[0]; o.async_ids_stack[2 * k + 1] = id[1]; f[7] = k + 1; id[0] = a; id[1] = t;
    },
    popAsyncContext() { const k = f[7] - 1; if (k < 0) return false; id[0] = o.async_ids_stack[2 * k]; id[1] = o.async_ids_stack[2 * k + 1]; res.pop(); f[7] = k; return k > 0; },
    clearAsyncIdStack() { id[0] = id[1] = 0; f[7] = 0; res.length = 0; },
    executionAsyncResource: () => ({}),
    queueDestroyAsyncId(a) { queue.push(a); if (queue.length === 1) N.later(() => { for (const x of queue.splice(0)) hooks?.destroy(x); }); },
  };
  return o;
};

// util.parseEnv and loadEnvFile: later keys win; a quoted value may span lines, and double quotes expand \n.
const dotenv = (text) => Object.fromEntries([...text.replace(/\r/g, '').matchAll(/^[ \t]*(?:export +)?([^=\n#][^=\n]*?)[ \t]*=[ \t]*(?:(["'`])([^]*?)\2[^\n]*|([^\n#]*))/gm)]
  .map(([, key, quote, quoted, plain]) => [key, quote === '"' ? quoted.replaceAll('\\n', '\n') : quoted ?? plain.trim()]));

let nowNs = () => 0; // set by the performance binding: the loop clock in ns
// histogram: exact counts in a Map (value -> count). Percentiles follow HdrHistogram's rank rule; an empty histogram reports as node does.
class Histogram {
  constructor(lo, top) { this.m = new Map(); this.n = 0; this.s = 0; this.q = 0; this.top = Number(top ?? Infinity); this.last = undefined; }
  record(v) { v = Number(v); this.m.set(v, (this.m.get(v) ?? 0) + 1); this.n++; this.s += v; this.q += v * v; }
  keys() { return [...this.m.keys()].sort((a, b) => a - b); }
  count() { return this.n; }
  countBigInt() { return BigInt(this.n); }
  min() { return this.n ? this.keys()[0] : 9223372036854775807; }
  max() { return this.n ? this.keys().at(-1) : 0; }
  minBigInt() { return this.n ? BigInt(this.min()) : 2n ** 63n - 1n; }
  maxBigInt() { return BigInt(this.max()); }
  mean() { return this.n ? this.s / this.n : NaN; }
  stddev() { return this.n ? Math.sqrt(Math.max(0, this.q / this.n - (this.s / this.n) ** 2)) : NaN; }
  exceeds() { let n = 0; for (const [v, c] of this.m) if (v > this.top) n += c; return n; }
  percentile(p) {
    if (!this.n) return 0;
    const target = Math.max(1, Math.trunc((p / 100) * this.n + 0.5)); let acc = 0;
    for (const v of this.keys()) { acc += this.m.get(v); if (acc >= target) return v; }
    return this.max();
  }
  percentileBigInt(p) { return BigInt(this.percentile(p)); }
  // HdrHistogram's percentile levels: 0, then each step halves the rest (50, 75, 87.5...), and the walk stops once every count is passed, then 100.
  percentiles(map) {
    map.clear(); const n = this.n; if (!n) return map;
    let cum = 0, level = 0;
    for (const v of this.keys()) {
      cum += this.m.get(v);
      while (level < 100 && 100 * cum / n >= level) { map.set(level, v); if (cum === n) break; level += 100 / 2 ** (Math.floor(Math.log2(100 / (100 - level))) + 1); }
      if (cum === n) break;
    }
    map.set(100, this.max());
    return map;
  }
  percentilesBigInt(map) { this.percentiles(map); for (const [k, v] of map) map.set(k, BigInt(v)); return map; }
  reset() { this.m.clear(); this.n = this.s = this.q = 0; this.last = undefined; }
  recordDelta() { const t = nowNs(); if (this.last !== undefined) this.record(Math.round(t - this.last)); this.last = t; }
  add(other) { for (const [v, c] of other.m) this.m.set(v, (this.m.get(v) ?? 0) + c); this.n += other.n; this.s += other.s; this.q += other.q; }
}
// The event-loop delay histogram: the gap between ticks of an unref'd interval, in ns.
const eld = (N) => class ELD extends Histogram {
  constructor(res) { super(1, Number.MAX_SAFE_INTEGER); this.res = res; this.t = undefined; }
  start() { if (!this.t) { this.last = undefined; this.t = N.require('timers').setInterval(() => this.recordDelta(), this.res); this.t.unref(); } return true; }
  stop() { if (this.t) { clearInterval(this.t); this.t = undefined; } return true; }
};

export default {
  blob,
  fs_event_wrap: (N) => ({ FSEvent: fsEvent(N) }),
  fs: (N) => ({ StatWatcher: statWatcher(N) }),
  async_wrap: asyncWrap,
  // The C++ heap is not measured here: its figures are zero, in the shape node returns.
  v8: (N) => ({ getCppHeapStatistics: () => ({ committed_size_bytes: 0, resident_size_bytes: 0, used_size_bytes: 0, space_statistics: [], type_names: [] }) }),
  util: (N) => ({ parseEnv: dotenv }),
  performance: (N) => { nowNs = () => N.now() * 1e6; return { Histogram, createELDHistogram: (r) => new (eld(N))(r) }; },
  process_methods: (N) => {
    return {
      _getActiveHandles: () => activeHandles().map((h) => h[N.isolateSymbols.owner_symbol] ?? h), // node reports each handle's JS owner, the socket or watcher
      _getActiveRequests: () => [], // pending requests are not kept anywhere: fs completes them on the next turn
      getActiveResourcesInfo() {
        const t = N.binding('timers'), out = [];
        for (let i = 0; i < (t.timeoutInfo?.[0] ?? 0); i++) out.push('Timeout');
        for (let i = 0; i < (N.immediateInfo?.[1] ?? 0); i++) out.push('Immediate');
        for (const x of activeHandles()) out.push(x.constructor.name === 'FSEvent' ? 'FSEventWrap' : x.constructor.name === 'StatWatcher' ? 'StatWatcher' : x.server ? 'TCPServerWrap' : 'TCPSocketWrap');
        return out;
      },
      loadEnvFile(path = '.env', given = N.env) {
        const b = N.slurp(path); if (typeof b === 'number') throw N.err(b, 'open', path);
        for (const [k, v] of Object.entries(dotenv(N.dec(b)))) if (!(k in given)) N.env[k] = v;
      },
    };
  },
};
