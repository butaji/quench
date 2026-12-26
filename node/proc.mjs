// The process itself: argv, env, credentials, os, and children made with fork and execve (process_wrap, spawn_sync, signal_wrap).
// A /proc or /etc file as text ('' when missing).
const rd = (N, p) => { const b = N.slurp(p); return typeof b === 'number' ? '' : N.dec(b); };
// MemTotal, MemAvailable... in bytes.
const mem = (N, k) => +(rd(N, '/proc/meminfo').match(new RegExp('^' + k + ':\\s*(\\d+)', 'm'))?.[1] ?? 0) * 1024;
// The name of signal n, as node reports it ('' for none).
const sigName = (N, n) => Object.keys(N.K.constants.os.signals).find((k) => N.K.constants.os.signals[k] === n) ?? '';
// Fills the error node's JS reads from ctx for the failed call r, and returns r.
const bad = (N, ctx, r, syscall) => { Object.assign(ctx, { errno: r, code: N.uv[r][0], message: N.uv[r][1], syscall }); return r; };
const dv = (b) => new DataView(b.buffer, b.byteOffset, b.byteLength);
// The rtattrs of a message body from offset o: type -> value bytes.
const attrs = (b, o) => { const r = {}; while (o + 4 <= b.length) { const l = b[o] | b[o + 1] << 8, t = b[o + 2] | b[o + 3] << 8; if (l < 4) break; r[t] = b.subarray(o + 4, o + l); o += (l + 3) & ~3; } return r; };
// A netlink dump of one request (RTM_GETLINK 18, RTM_GETADDR 22; len is the whole message): [{ type, b }], b the body after the header.
const dump = (N, type, len) => {
  const { sys } = N, s = sys('socket', 16, 3 | N.C.O_CLOEXEC, 0), msgs = [];
  if (s < 0) return msgs;
  const req = new Uint8Array(len), v = new DataView(req.buffer), nl = new Uint8Array(12);
  v.setUint32(0, len, true); v.setUint16(4, type, true); v.setUint16(6, 0x301, true); v.setUint32(8, 1, true); nl[0] = 16; // NLM_F_REQUEST|NLM_F_DUMP; AF_NETLINK
  sys('sendto', s, req, len, 0, nl, 12);
  const buf = new Uint8Array(32768), bv = new DataView(buf.buffer);
  let done = false;
  while (!done) {
    const n = sys('recvfrom', s, buf, buf.length, 0, 0, 0);
    if (n <= 0) break;
    for (let o = 0; o + 16 <= n && !done;) {
      const l = bv.getUint32(o, true), t = bv.getUint16(o + 4, true);
      if (t === 3) done = true; else msgs.push({ type: t, b: buf.slice(o + 16, o + l) }); // NLMSG_DONE
      o += (l + 3) & ~3;
    }
  }
  sys('close', s);
  return msgs;
};
// The fds of a child's stdio: src[i] is what the child gets as fd i (-1 for none); own are the child's ends, closed in the parent after the fork; parent[i] is the parent's end of pipe i.
const stdio = (N, list) => {
  const { sys } = N, src = [], own = [], parent = [];
  list.forEach((s, i) => {
    let f = -1;
    if (s.type === 'ignore') f = sys('open', '/dev/null', 2 | N.C.O_CLOEXEC, 0);
    else if (s.type === 'pipe' || s.type === 'overlapped') [parent[i], f] = N.pair(); // as libuv makes it
    else if (s.type === 'inherit' || s.type === 'fd') f = s.fd;
    else if (s.type === 'wrap') f = s.handle.fd ?? -1;
    src.push(f);
    if (f >= 0 && (s.type === 'ignore' || s.type === 'pipe' || s.type === 'overlapped')) own.push(f);
  });
  return { src, own, parent };
};
// Forks and execs o.file in the child (its cwd, uid, gid, session and fds as o says). A child that cannot exec sends -errno down a close-on-exec pipe. Returns the pid, or -errno.
const launch = (N, o, src) => {
  const { sys } = N, ef = new Int32Array(2), argv = o.args.map(String);
  sys('pipe2', ef, N.C.O_CLOEXEC);
  const pid = sys('fork');
  if (pid === 0) {
    // The child: system calls only, until execve.
    const fail = (r) => { sys('write', ef[1], new Int32Array([r]), 4); sys('exit_group', 127); };
    const ok = (r) => r < 0 ? fail(r) : r;
    const env = o.envPairs ?? Object.entries(N.env).map((e) => e.join('=')), file = o.file;
    if (o.detached) ok(sys('setsid'));
    // Two steps, so that a source fd that is also a target is not overwritten before it is read.
    const hi = src.map((f) => f < 0 ? -1 : ok(sys('fcntl', f, N.C.F_DUPFD_CLOEXEC, 100)));
    hi.forEach((f, i) => { if (f < 0) return; ok(sys('dup2', f, i)); if (i < 3) N.nonblock(i, false); });
    if (o.cwd) ok(sys('chdir', o.cwd));
    if (o.gid != null) ok(sys('setgid', o.gid));
    if (o.uid != null) ok(sys('setuid', o.uid));
    sys('rt_sigprocmask', N.C.SIG_SETMASK, new Uint8Array(8), 0, 8); // the child starts with no blocked signal
    // PATH is searched in the child's own env; ENOENT moves on, EACCES is reported if nothing else runs.
    const dirs = file.includes('/') ? [file] : (env.find((e) => e.startsWith('PATH=')) ?? 'PATH=/usr/local/bin:/usr/bin:/bin').slice(5).split(':').map((d) => (d || '.') + '/' + file);
    let err = -N.C.ENOENT;
    for (const p of dirs) { const r = sys('execve', p, argv, env); if (r === -N.C.ENOENT || r === -N.C.ENOTDIR) continue; if (r === -N.C.EACCES) err = r; else fail(r); }
    fail(err);
  }
  sys('close', ef[1]);
  if (pid < 0) { sys('close', ef[0]); return pid; }
  const b = new Int32Array(1), n = sys('read', ef[0], b, 4); // EOF (the exec closed the pipe) means it started
  sys('close', ef[0]);
  if (n === 4) { sys('wait4', pid, 0, 0, 0); return b[0]; }
  return pid;
};
const rss = (N) => { if (N.MAC) { const b = new BigInt64Array(18); N.sys('getrusage', 0, b); return Number(b[4]); } return +rd(N, '/proc/self/statm').split(' ')[1] * 4096; };

export default {
  process_methods(N) {
    const { sys } = N, buf = new ArrayBuffer(24), u = new Uint32Array(buf), b64 = new BigInt64Array(buf);
    const ns = () => { const t = new BigInt64Array(2); sys('clock_gettime', 1, t); return t; };
    const usage = (who, a) => { const b = new BigInt64Array(18); sys('getrusage', who, b); a[0] = Number(b[0]) * 1e6 + Number(b[1]); a[1] = Number(b[2]) * 1e6 + Number(b[3]); for (let i = 2; i < a.length; i++) a[i] = Number(b[i + 2]); };
    return {
      patchProcessObject(p) {
        const text = (v) => { if (typeof v === 'symbol') throw new TypeError('Cannot convert a Symbol value to a string'); return String(v); };
        const env = new Proxy(N.env, { set(t, k, v) { t[text(k)] = text(v); return true; }, defineProperty(t, k, d) { if (!('value' in d) || !d.configurable || !d.writable || !d.enumerable) throw N.fault('ERR_INVALID_OBJECT_DEFINE_PROPERTY', "'process.env' only accepts a configurable, writable, and enumerable data descriptor"); t[text(k)] = text(d.value); return true; } });
        const now = { argv: [...N.argv], execArgv: N.execArgv, env, pid: sys('getpid'), ppid: sys('getppid'), execPath: N.execPath };
        if (p.arch) { for (const k in now) p[k] = now[k]; return; }
        for (const [k, v] of Object.entries({ version: 'v' + N.K.versions.node, versions: { ...N.K.versions }, arch: N.ARCH, platform: N.MAC ? 'darwin' : 'linux', release: ((u) => ({ name: 'node', lts: N.K.lts, sourceUrl: u + '.tar.gz', headersUrl: u + '-headers.tar.gz' }))(`https://nodejs.org/download/release/v${N.K.versions.node}/node-v${N.K.versions.node}`), title: 'node', debugPort: N.K.options['--inspect-port'].value.port, features: p.features ?? {}, ...now })) Object.defineProperty(p, k, { __proto__: null, value: v, writable: true, enumerable: true, configurable: true });
        Object.defineProperty(p, N.privateSymbols.exit_info_private_symbol, { __proto__: null, value: new Int32Array(3), enumerable: false });
      },
      hrtimeBuffer: u, setEmitWarningSync() {},
      hrtime() { const [s, n] = ns(); u[0] = Number(s >> 32n); u[1] = Number(s & 0xffffffffn); u[2] = Number(n); }, hrtimeBigInt() { const [s, n] = ns(); b64[0] = s * 1000000000n + n; },
      cwd() { const b = new Uint8Array(4096), n = sys('getcwd', b, 4096); if (n < 0) throw N.err(n, 'uv_cwd'); return N.dec(b, 0, n - 1); }, chdir(d) { const r = sys('chdir', d); if (r < 0) throw N.err(r, 'chdir', process_cwd(), d); },
      umask(m) { const old = sys('umask', m ?? 0); if (m === undefined) sys('umask', old); return old; }, reallyExit: (c) => N.exit(c), // JS runs on a thread other than the main one, which does not block signals: our own signals go to this thread (tgkill), where a signalfd reads them.
      _kill: (pid, sig) => pid === sys('getpid') && sig > 0 ? sys('tgkill', pid, sys('gettid'), sig) : sys('kill', pid, sig), abort: () => sys('tgkill', sys('getpid'), sys('gettid'), N.C.SIGABRT), uptime: () => N.tick() / 1000,
      memoryUsage(a) { a.set([rss(N), ...N.H.heap(), 0, 0]); }, rss: () => rss(N), availableMemory: () => mem(N, 'MemAvailable'), constrainedMemory: () => 0, resourceUsage: (a) => usage(0, a), cpuUsage: (a) => usage(0, a), threadCpuUsage: (a) => usage(1, a),
    };
    function process_cwd() { return N.binding('process_methods').cwd(); }
  },
  credentials: (N) => {
    const { sys } = N;
    return {
      safeGetenv: (k) => N.process.env[k], implementsPosixCredentials: true,
      getuid: () => sys('getuid'), geteuid: () => sys('geteuid'), getgid: () => sys('getgid'), getegid: () => sys('getegid'),
      getgroups() { const b = new Uint32Array(256), n = sys('getgroups', 256, b); return [...new Set([...b.subarray(0, Math.max(0, n)), sys('getegid')])]; },
      setuid: (id) => sys('setuid', id), setgid: (id) => sys('setgid', id), seteuid: (id) => sys('setreuid', -1, id), setegid: (id) => sys('setregid', -1, id),
      setgroups: (g) => sys('setgroups', g.length, new Uint32Array(g)),
      getTempDir: () => { const e = N.process.env; return (e.TMPDIR || e.TMP || e.TEMP || e.TEMPDIR || '/tmp').replace(/(.)\/$/, '$1'); }, // uv_os_tmpdir's order, without a trailing slash
    };
  },
  os: (N) => {
    const { sys } = N;
    const cpuLines = () => rd(N, '/proc/stat').split('\n').filter((l) => /^cpu\d/.test(l));
    return {
      getOSInformation() { const w = N.MAC ? 256 : 65, b = new Uint8Array(w * 6); N.MAC ? N.c('uname', b) : N.sys('uname', b); const s = (i) => { let e = i * w; while (b[e]) e++; return N.dec(b, i * w, e); }; return [s(0), s(3), s(2), s(4)]; },
      getHostname() { const w = N.MAC ? 256 : 65, b = new Uint8Array(w * 6); N.MAC ? N.c('uname', b) : N.sys('uname', b); let e = w; while (b[e]) e++; return N.dec(b, w, e); },
      isBigEndian: false, getHomeDirectory: () => N.process.env.HOME || '/',
      getAvailableParallelism: () => cpuLines().length,
      // Per CPU: model, MHz, then user, nice, sys, idle, irq in ms (/proc/stat counts USER_HZ = 100 ticks a second).
      getCPUs() {
        const info = rd(N, '/proc/cpuinfo'), models = [...info.matchAll(/^model name\s*:\s*(.*)$/gm)].map((m) => m[1]), mhz = [...info.matchAll(/^cpu MHz\s*:\s*(.*)$/gm)].map((m) => Math.floor(m[1]));
        const out = []; cpuLines().forEach((l, i) => { const t = l.trim().split(/\s+/).slice(1).map(Number); out.push(models[i] ?? '', mhz[i] ?? 0, t[0] * 10, t[1] * 10, t[2] * 10, t[3] * 10, t[5] * 10); });
        return out;
      },
      getTotalMem: () => mem(N, 'MemTotal'), getFreeMem: () => mem(N, 'MemAvailable'),
      getUptime: () => +rd(N, '/proc/uptime').split(' ')[0],
      getLoadAvg(a) { const f = rd(N, '/proc/loadavg').split(' '); a[0] = +f[0]; a[1] = +f[1]; a[2] = +f[2]; },
      // One row per IPv4 address: name, address, netmask, family, mac, internal, scopeid (-1 for IPv4).
      getInterfaceAddresses() {
        const links = dump(N, 18, 32).filter((m) => m.type === 16).map(({ b }) => { const a = attrs(b, 16); return { idx: dv(b).getInt32(4, true), loop: (dv(b).getUint32(8, true) & 8) !== 0, name: a[3] ? N.dec(a[3]).split('\0')[0] : '', mac: a[1] ? [...a[1]].map((x) => x.toString(16).padStart(2, '0')).join(':') : '00:00:00:00:00:00' }; });
        const out = [];
        for (const { type, b } of dump(N, 22, 24)) {
          if (type !== 20 || b[0] !== 2) continue; // RTM_NEWADDR, AF_INET
          const a = attrs(b, 8), ip = a[2] ?? a[1], p = b[1], mask = p ? (0xffffffff << (32 - p)) >>> 0 : 0, l = links.find((x) => x.idx === dv(b).getInt32(4, true)) ?? {};
          out.push(l.name ?? '', [...ip].join('.'), [mask >>> 24, mask >>> 16 & 255, mask >>> 8 & 255, mask & 255].join('.'), 'IPv4', l.mac ?? '00:00:00:00:00:00', !!l.loop, -1);
        }
        return out;
      },
      getPriority(pid, ctx) { const r = sys('getpriority', 0, pid); if (r < 0) { bad(N, ctx, r, 'uv_os_getpriority'); return undefined; } return 20 - r; }, // the raw call returns 20 - nice
      setPriority(pid, p, ctx) { const r = sys('setpriority', 0, pid, p); return r < 0 ? bad(N, ctx, r, 'uv_os_setpriority') : 0; },
      getUserInfo(o, ctx) {
        const uid = sys('getuid'), f = rd(N, '/etc/passwd').split('\n').map((l) => l.split(':')).find((x) => x[2] === String(uid));
        if (!f) { bad(N, ctx, -N.C.ENOENT, 'uv_os_get_passwd'); return undefined; }
        return { uid, gid: +f[3], username: f[0], homedir: f[5], shell: f[6] };
      },
    };
  },
  process_wrap: (N) => {
    const { sys } = N;
    return { Process: class Process {
      spawn(o) {
        const io = stdio(N, o.stdio), r = launch(N, o, io.src);
        io.own.forEach((f) => sys('close', f));
        // Like libuv, a child that did not start leaves its pipes open at the parent end, so they read EOF.
        o.stdio.forEach((s, i) => { if (s.handle && io.parent[i] !== undefined) s.handle.open(io.parent[i]); });
        if (r < 0) return r;
        this.pid = r; this.pidfd = sys('pidfd_open', r, 0); // a pidfd is readable when the child has exited
        N.watch(this.pidfd, 1, () => N.later(() => this.reap()), this);
        return 0;
      }
      reap() {
        N.watch(this.pidfd, 0); sys('close', this.pidfd); this.pidfd = undefined;
        const st = new Int32Array(1); sys('wait4', this.pid, st, 0, 0);
        const sig = st[0] & 0x7f;
        this.onexit(sig ? 0 : (st[0] >> 8) & 255, sigName(N, sig));
      }
      kill(sig) { return sys('kill', this.pid, sig); }
      close(cb) { if (this.pidfd !== undefined) { N.watch(this.pidfd, 0); sys('close', this.pidfd); this.pidfd = undefined; } if (cb) N.loop.closing.push(cb); }
      ref() { this.refed = true; } unref() { this.refed = false; } hasRef() { return this.refed !== false; } getAsyncId() { return 0; }
    } };
  },
  spawn_sync: (N) => {
    const { sys } = N;
    return { spawn(o) { N.scopes.clear();
      const io = stdio(N, o.stdio), pipes = o.stdio.map((s, i) => io.parent[i] === undefined ? null : { i, fd: io.parent[i], w: i === 0, data: s.input && N.u8(s.input).slice(), pos: 0, chunks: [], size: 0, done: false });
      const shut = (p) => { if (!p.done) { p.done = true; sys('close', p.fd); } };
      const pid = launch(N, o, io.src);
      io.own.forEach((f) => sys('close', f));
      if (pid < 0) { pipes.forEach((p) => p && shut(p)); return { error: pid, status: null, signal: null, output: null, pid: 0 }; }
      pipes.forEach((p) => { if (!p) return; if (p.w && !p.data) shut(p); else N.nonblock(p.fd); }); // no input: the child reads EOF
      const pf = sys('pidfd_open', pid, 0), t = o.timeout > 0 ? N.now() + o.timeout : 0;
      let error = 0, exited = false, killed = false;
      const kill = (e) => { if (killed) return; killed = true; error = e; pipes.forEach((p) => p && shut(p)); sys('kill', pid, o.killSignal || N.C.SIGTERM); };
      for (;;) {
        const live = pipes.filter((p) => p && !p.done);
        if (!live.length && exited) break;
        if (t && !killed && N.now() >= t) kill(-N.C.ETIMEDOUT);
        const p = new Int32Array(2 * live.length + 2);
        p[0] = exited ? -1 : pf; p[1] = 1; // POLLIN on the pidfd
        live.forEach((s, k) => { p[2 * k + 2] = s.fd; p[2 * k + 3] = s.w ? 4 : 1; }); // POLLOUT for input, POLLIN for output
        sys('poll', p, live.length + 1, t && !killed ? Math.ceil(t - N.now()) : -1);
        if (p[1] >> 16) exited = true;
        live.forEach((s, k) => {
          const ev = p[2 * k + 3] >> 16;
          if (!ev) return;
          if (s.w) {
            if (ev & 0x18) return shut(s); // POLLERR, POLLHUP: the child closed its stdin
            const len = s.data.length - s.pos, r = sys('write', s.fd, s.data.subarray(s.pos), len);
            if (r > 0) s.pos += r;
            if (s.pos >= s.data.length || (r < 0 && r !== -N.C.EAGAIN)) shut(s);
          } else {
            const b = new Uint8Array(65536), n = sys('read', s.fd, b, 65536);
            if (n > 0) { s.chunks.push(b.slice(0, n)); s.size += n; if (s.size > o.maxBuffer) kill(-N.C.ENOBUFS); }
            else if (n !== -N.C.EAGAIN) shut(s);
          }
        });
      }
      sys('close', pf);
      const st = new Int32Array(1); sys('wait4', pid, st, 0, 0);
      const sig = st[0] & 0x7f, B = N.require('buffer').Buffer;
      return { status: sig ? null : (st[0] >> 8) & 255, signal: sig ? sigName(N, sig) : null, output: o.stdio.map((s, i) => pipes[i] && !pipes[i].w ? B.from(N.join(pipes[i].chunks)) : null), pid, ...(error ? { error } : {}) };
    } };
  },
  signal_wrap: (N) => {
    const { sys } = N;
    return { Signal: class Signal {
      // Blocks signal sig, and reads it from a signalfd when it arrives.
      start(sig) {
        if (!(sig > 0 && sig < 65)) return -N.C.EINVAL;
        if (N.MAC) {
          const set = new Uint32Array([1 << (sig - 1)]);
          sys('rt_sigprocmask', N.C.SIG_BLOCK, set, 0, 4);
          const fd = N.c('kqueue');
          if (fd < 0) { sys('rt_sigprocmask', N.C.SIG_UNBLOCK, set, 0, 4); return -N.C.EMFILE; }
          sys('fcntl', fd, 2, 1);
          const ev = new Uint8Array(32), dv = new DataView(ev.buffer), ts0 = new Uint8Array(16);
          dv.setBigUint64(0, BigInt(sig), true); dv.setInt16(8, -6, true); dv.setUint16(10, 1, true);
          if (N.c('kevent', fd, ev, 1, 0, 0, 0) < 0) { sys('close', fd); sys('rt_sigprocmask', N.C.SIG_UNBLOCK, set, 0, 4); return -N.C.EINVAL; }
          this.fd = fd; this.set = set;
          N.watch(fd, 1, () => { while (N.c('kevent', fd, 0, 0, ev, 1, ts0) > 0) this.onsignal(sig); }, this);
          return 0;
        }
        const set = new BigUint64Array([1n << BigInt(sig - 1)]);
        sys('rt_sigprocmask', N.C.SIG_BLOCK, set, 0, 8);
        const fd = sys('signalfd4', -1, set, 8, N.C.O_NONBLOCK | N.C.O_CLOEXEC);
        if (fd < 0) { sys('rt_sigprocmask', N.C.SIG_UNBLOCK, set, 0, 8); return fd; }
        this.fd = fd; this.set = set;
        const b = new Uint8Array(128), d = new DataView(b.buffer);
        N.watch(fd, 1, () => { while (sys('read', fd, b, 128) === 128) this.onsignal(d.getUint32(0, true)); }, this);
        return 0;
      }
      close(cb) {
        if (this.fd !== undefined) { N.watch(this.fd, 0); sys('close', this.fd); sys('rt_sigprocmask', N.C.SIG_UNBLOCK, this.set, 0, N.MAC ? 4 : 8); this.fd = undefined; }
        if (cb) N.loop.closing.push(cb);
      }
      ref() { this.refed = true; } unref() { this.refed = false; } hasRef() { return this.refed !== false; } getAsyncId() { return 0; }
    } };
  },
};
