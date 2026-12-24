// Sockets over system calls and the poll loop (N.watch). One stream class serves tcp_wrap, pipe_wrap and tty_wrap; cares_wrap resolves names from /etc/hosts and resolv.conf over UDP.
// The shared machinery, built once per run: addresses, the stream class, name lookup.
const build = (N) => {
  const { sys, enc, dec, C } = N, NONBLOCK_CLOEXEC = C.O_NONBLOCK | C.O_CLOEXEC;
  const view = (b, o) => new Uint8Array(b.buffer, b.byteOffset + o, b.length - o);
  const txt = (f) => { const b = N.slurp(f); return typeof b === 'number' ? '' : dec(b); };
  const sock = (fam, type) => sys('socket', fam, type | NONBLOCK_CLOEXEC, 0);
  let aid = 0; N.nextId = () => ++aid;
  const RB = new Uint8Array(65536); // one read buffer: each read copies out only the bytes it got

  // Addresses: text to bytes and back. IPv6 text is RFC 5952 (the longest run of zero groups is compressed).
  const p4 = (s) => { const p = String(s).split('.'); return p.length === 4 && p.every((x) => /^\d{1,3}$/.test(x) && +x < 256) ? Uint8Array.from(p, Number) : null; };
  const p6 = (s) => {
    s = String(s).replace(/(\d+)\.(\d+)\.(\d+)\.(\d+)$/, (_, a, b, c, d) => (a << 8 | b).toString(16) + ':' + (c << 8 | d).toString(16));
    const [h, t, x] = s.split('::'); if (x !== undefined) return null;
    const hs = h ? h.split(':') : [], ts = t ? t.split(':') : [], z = 8 - hs.length - ts.length;
    if (z < 0 || (t === undefined && z)) return null;
    const g = [...hs, ...Array(z).fill('0'), ...ts], b = new Uint8Array(16);
    for (let i = 0; i < 8; i++) { if (!/^[0-9a-f]{1,4}$/i.test(g[i])) return null; const v = parseInt(g[i], 16); b[2 * i] = v >> 8; b[2 * i + 1] = v & 255; }
    return b;
  };
  const f6 = (b) => {
    const g = []; for (let i = 0; i < 16; i += 2) g.push(b[i] << 8 | b[i + 1]);
    let bi = -1, bl = 1; for (let i = 0; i < 8;) { let j = i; while (j < 8 && !g[j]) j++; if (j - i > bl) { bl = j - i; bi = i; } i = Math.max(j, i + 1); }
    const h = g.map((x) => x.toString(16));
    if (bi === 0 && (bl === 6 || bl === 5 && g[5] === 0xffff)) return `::${bl === 5 ? 'ffff:' : ''}${b.subarray(12).join('.')}`;
    return bi < 0 ? h.join(':') : h.slice(0, bi).join(':') + '::' + h.slice(bi + bl).join(':');
  };
  const sa4 = (ip, port) => { const b = new Uint8Array(16); b[0] = 2; b[2] = port >> 8; b[3] = port & 255; b.set(p4(ip) ?? [0, 0, 0, 0], 4); return b; };
  const sa6 = (ip, port) => { const b = new Uint8Array(28); b[0] = 10; b[2] = port >> 8; b[3] = port & 255; b.set(p6(ip) ?? new Uint8Array(16), 8); return b; };
  const sun = (p) => { const e = enc(p), b = new Uint8Array(3 + e.length); b[0] = 1; b.set(e, 2); return b; };
  const parseSA = (a) => (a[0] === 2 ? { family: 'IPv4', address: [...a.subarray(4, 8)].join('.'), port: a[2] << 8 | a[3] } : a[0] === 10 ? { family: 'IPv6', address: f6(a.subarray(8, 24)), port: a[2] << 8 | a[3] } : {});

  // What every stream handle has: reads go to handle.onread(arrayBuffer) with streamBaseState set as stream_base_commons.js expects, or to the TLS stream over this one (tap); every kind of write ends in writeBytes(req, bytes).
  const StreamBase = N.StreamBase = class {
    bytesRead = 0; bytesWritten = 0; isStreamBase = true;
    /** N bytes came in B, or N is why no more will. */
    give(n, b) {
      if (this.tap) return this.tap(n, b);
      const s = N.streamState; s[0] = n; s[1] = 0; if (n <= 0) { this.onread(undefined); return; }
      this.bytesRead += n; if (!this.ubuf) { this.onread(b.slice(0, n).buffer); return; }
      for (let i = 0; i < n;) { const u = this.ubuf, p = b.slice(i, Math.min(n, i + u.length)); u.set(p); i += s[0] = p.length; const next = this.onread(undefined); if (ArrayBuffer.isView(next)) this.ubuf = next; }
    }
    useUserBuffer(b) { this.ubuf = b; }
    writeBuffer(req, b) { return this.writeBytes(req, b); }
    writeUtf8String(req, s, handle) { return this.writeBytes(req, enc(s), handle); }
    writeAsciiString(req, s) { return this.writeBytes(req, N.bytes(s, 4)); }
    writeLatin1String(req, s) { return this.writeBytes(req, N.bytes(s, 4)); }
    writeUcs2String(req, s) { return this.writeBytes(req, N.bytes(s, 3)); }
    writev(req, chunks, all) { const ps = []; if (all) ps.push(...chunks); else for (let i = 0; i < chunks.length; i += 2) ps.push(typeof chunks[i] === 'string' ? N.bytes(chunks[i], N.encoding(chunks[i + 1])) : chunks[i]); return this.writeBytes(req, N.join(ps)); }
  };
  /** sendmsg or recvmsg of N bytes at B over the socket FD, with a file descriptor beside them: [result, the received one]. */
  const passed = (call, fd, b, n, give = -1) => {
    const c = Int32Array.of(give < 0 ? 0 : 20, 0, C.SOL_SOCKET, C.SCM_RIGHTS, give, 0); if (give < 0) c.fill(0);
    const r = sys(call, fd, [0, 0, [b, n], 1, c, 24, 0], call === 'recvmsg' ? C.MSG_CMSG_CLOEXEC : C.MSG_NOSIGNAL); return [r, give < 0 && c[0] ? c[4] : undefined];
  };
  /** The handle for a socket another process passed. */
  const received = (fd) => { const v = new Int32Array(1), ask = (o) => { sys('getsockopt', fd, C.SOL_SOCKET, o, v, new Uint32Array([4])); return v[0]; }, h = new (ask(C.SO_TYPE) === C.SOCK_DGRAM ? UDP : ask(C.SO_DOMAIN) === C.AF_UNIX ? Pipe : TCP)(); h.fd = fd; return h; };
  // A stream over a non-blocking fd. Writes queue behind POLLOUT and finish with req.oncomplete(status, handle, error).
  class Stream extends StreamBase {
    fd = -1; wq = []; flowing = false; server = false; connecting = null; refed = true;
    get writeQueueSize() { return this.wq.reduce((n, it) => n + (it.shut ? 0 : it.b.length - it.o), 0); }
    arm() { if (this.fd < 0) return; N.watch(this.fd, (this.flowing || this.server ? C.POLLIN : 0) | (this.wq.length || this.connecting ? C.POLLOUT : 0), (r) => this.event(r), this); }
    event(r) {
      if (this.connecting) return this.connected();
      if (this.server) return this.accept();
      if (r & (C.POLLOUT | C.POLLERR | C.POLLHUP)) this.flush();
      if (this.fd >= 0 && this.flowing && (r & (C.POLLIN | C.POLLERR | C.POLLHUP))) this.read();
    }
    read() {
      const b = RB.subarray(0, this.tap ? 65536 : Math.min(this.ubuf?.length ?? 65536, 65536)), [n, fd] = this.ipc ? passed('recvmsg', this.fd, b, b.length) : [sys('read', this.fd, b, b.length)];
      if (n === -C.EAGAIN) return; if (fd !== undefined) this.pendingHandle = received(fd);
      if (n <= 0) { this.flowing = false; this.arm(); }
      this.give(n || C.UV__EOF, b);
    }
    accept() {
      for (; this.fd >= 0;) {
        const a = new Uint8Array(128), l = new Uint32Array([128]), c = sys('accept4', this.fd, a, l, NONBLOCK_CLOEXEC);
        if (c === -C.EAGAIN) return;
        if (c < 0) return this.onconnection(c);
        const h = new this.constructor(); h.fd = c; this.onconnection(0, h);
      }
    }
    connected() {
      const e = new Int32Array(1), req = this.connecting; sys('getsockopt', this.fd, C.SOL_SOCKET, C.SO_ERROR, e, new Uint32Array([4]));
      this.connecting = null; this.arm(); req.oncomplete(e[0] ? -e[0] : 0, this, req, true, true);
    }
    conn(req, fam, sa) {
      if (this.fd < 0) { const f = sock(fam, 1); if (f < 0) return f; this.fd = f; }
      const r = sys('connect', this.fd, sa, sa.length);
      if (r < 0 && r !== -C.EINPROGRESS) { N.later(() => req.oncomplete(r, this, req, true, true)); return 0; }
      this.connecting = req; this.arm(); return 0;
    }
    bindSA(fam, sa, flags = 0) {
      if (this.fd < 0) { const f = sock(fam, 1); if (f < 0) return f; this.fd = f; }
      const one = Int32Array.of(1);
      sys('setsockopt', this.fd, C.SOL_SOCKET, C.SO_REUSEADDR, one, 4);
      if (flags & C.UV_TCP_IPV6ONLY) sys('setsockopt', this.fd, C.IPPROTO_IPV6, C.IPV6_V6ONLY, one, 4);
      if (flags & C.UV_TCP_REUSEPORT) sys('setsockopt', this.fd, C.SOL_SOCKET, C.SO_REUSEPORT, one, 4);
      return sys('bind', this.fd, sa, sa.length);
    }
    listen(n) { if (this.fd < 0) return -C.EINVAL; const r = sys('listen', this.fd, n); if (r < 0) return r; this.server = true; this.arm(); return 0; }
    // Writes: go() writes what the kernel takes now; the rest waits in wq for POLLOUT.
    go(it) {
      while (it.o < it.b.length) {
        const n = it.handle ? passed('sendmsg', this.fd, it.b, it.b.length, it.handle.fd)[0] : sys('write', this.fd, view(it.b, it.o), it.b.length - it.o);
        if (n === -C.EAGAIN) return 0;
        if (n === -C.EINTR) continue;
        if (n < 0) return n;
        it.o += n; it.handle = undefined;
      }
      return 0;
    }
    writeBytes(req, b, handle) {
      const s = N.streamState, it = { b, o: 0, req, handle };
      s[2] = b.length; s[3] = 0; this.bytesWritten += b.length;
      if (this.fd < 0) return -C.EBADF;
      const r = this.wq.length ? 0 : this.go(it);
      if (r < 0) return r;
      if (it.o < b.length) { this.wq.push(it); s[3] = 1; this.arm(); }
      return 0;
    }
    flush() {
      while (this.wq.length) {
        const it = this.wq[0];
        if (it.shut) { this.wq.shift(); const r = sys('shutdown', this.fd, 1); N.later(() => it.req.oncomplete(r < 0 ? r : 0, this, undefined)); continue; }
        const r = this.go(it);
        if (r < 0) { for (const x of this.wq.splice(0)) x.req.oncomplete(r, this, undefined); break; }
        if (it.o < it.b.length) break;
        this.wq.shift(); it.req.oncomplete(0, this, undefined);
      }
      this.arm();
    }
    shutdown(req) { if (this.fd < 0) return -C.ENOTCONN; this.wq.push({ shut: 1, req }); if (this.wq.length === 1) this.flush(); return 0; }
    hasPendingRead() { return this.fd >= 0 && N.sys('poll', new Int32Array([this.fd, C.POLLIN]), 1, 0) > 0; }
    readStart() { if (this.fd < 0) return -C.EBADF; this.flowing = true; this.arm(); return 0; }
    readStop() { this.flowing = false; this.arm(); return 0; }
    close(cb) {
      if (this.fd >= 0) { N.watch(this.fd, 0); sys('close', this.fd); this.fd = -1; }
      this.flowing = false; this.server = false; this.connecting = null;
      if (this.path) { sys('unlink', this.path); this.path = null; }
      for (const it of this.wq.splice(0)) if (it.req) N.later(() => it.req.oncomplete(-C.ECANCELED, this, undefined));
      N.later(() => cb?.call(this));
    }
    reset(cb) { if (this.fd < 0) return -C.EBADF; sys('setsockopt', this.fd, C.SOL_SOCKET, C.SO_LINGER, Int32Array.of(1, 0), 8); this.close(cb); return 0; }
    open(fd) { const f = sys('fcntl', fd, C.F_GETFL, 0); if (f < 0) return f; if (fd !== 1 && fd !== 2) N.nonblock(fd); this.fd = fd; return 0; } // stdout and stderr stay blocking, as node's pipes are synchronous on Linux (children inherit them)
    setBlocking(on) { N.nonblock(this.fd, !on); return 0; }
  }
  class TCP extends Stream {
    bind(ip, port, flags) { return this.bindSA(2, sa4(ip, port), flags); }
    bind6(ip, port, flags) { return this.bindSA(10, sa6(ip, port), flags); }
    connect(req, ip, port) { return this.conn(req, 2, sa4(ip, port)); }
    connect6(req, ip, port) { return this.conn(req, 10, sa6(ip, port)); }
    getsockname(out) { return sname(this.fd, out, 0); }
    getpeername(out) { return sname(this.fd, out, 1); }
    setNoDelay(on) { return sys('setsockopt', this.fd, C.IPPROTO_TCP, C.TCP_NODELAY, Int32Array.of(on ? 1 : 0), 4); }
    setKeepAlive(on, delay) { const r = sys('setsockopt', this.fd, C.SOL_SOCKET, C.SO_KEEPALIVE, Int32Array.of(on ? 1 : 0), 4); return r < 0 || !on ? r : sys('setsockopt', this.fd, C.IPPROTO_TCP, C.TCP_KEEPIDLE, Int32Array.of(delay), 4); }
  }
  class Pipe extends Stream {
    constructor(type) { super(); this.ipc = type === 2 /* IPC */; }
    bind(path) { this.path = path; return this.bindSA(1, sun(path)); }
    connect(req, path) { return this.conn(req, 1, sun(path)); }
    // The flags are UV_READABLE (1) and UV_WRITABLE (2): libuv turns them into permission bits on the socket file.
    fchmod(f) { return sys('chmod', this.path, (f & C.UV_READABLE ? 0o444 : 0) | (f & C.UV_WRITABLE ? 0o222 : 0)); }
  }
  class TTY extends Stream {
    constructor(fd, ctx) { super(); const r = this.open(fd); if (r < 0) Object.assign(ctx, { code: N.uv[r]?.[0] ?? 'UNKNOWN', errno: r, syscall: 'uv_tty_init' }); }
    getWindowSize(a) { const w = new Uint16Array(4), r = sys('ioctl', this.fd, C.TIOCGWINSZ, w); if (r < 0) return r; a[0] = w[1]; a[1] = w[0]; return 0; }
    // Raw mode as libuv sets it: no echo, no line editing, no signals, 8-bit characters; the saved state is restored.
    setRawMode(on) {
      const t = new Uint8Array(36), v = new DataView(t.buffer), r = sys('ioctl', this.fd, C.TCGETS, t);
      if (r < 0) return r;
      if (on) {
        this.orig ??= t.slice();
        v.setUint32(0, v.getUint32(0, true) & ~(C.BRKINT | C.ICRNL | C.INPCK | C.ISTRIP | C.IXON), true); v.setUint32(4, v.getUint32(4, true) | C.ONLCR, true);
        v.setUint32(8, v.getUint32(8, true) | C.CS8, true); v.setUint32(12, v.getUint32(12, true) & ~(C.ECHO | C.ICANON | C.IEXTEN | C.ISIG), true);
        t[17 + 6] = 1; t[17 + 5] = 0;
      } else if (this.orig) t.set(this.orig); else return 0;
      return sys('ioctl', this.fd, C.TCSETS, t);
    }
  }
  // A datagram socket: recvfrom per POLLIN for onmessage(nread, handle, buf, rinfo); sendto (or write when connected) answers n + 1 for a synchronous send, as dgram expects.
  class UDP {
    fd = -1; flowing = false; refed = true;
    arm() { if (this.fd >= 0) N.watch(this.fd, this.flowing ? 1 : 0, () => this.recv(), this); }
    recv() {
      for (; this.flowing && this.fd >= 0;) {
        const a = new Uint8Array(128), l = new Uint32Array([128]), n = sys('recvfrom', this.fd, RB, 65536, 0, a, l);
        if (n === -C.EAGAIN) return;
        if (n < 0) return this.onmessage(n, this);
        this.onmessage(n, this, N.require('buffer').Buffer.from(RB.subarray(0, n)), parseSA(a));
      }
    }
    fdOf(v6) { if (this.fd >= 0) return 0; const f = sock(v6 ? C.AF_INET6 : C.AF_INET, C.SOCK_DGRAM); if (f < 0) return f; this.fd = f; return 0; }
    bind(ip, port, flags = 0) {
      const v6 = ip.includes(':'), e = this.fdOf(v6); if (e < 0) return e;
      const one = Int32Array.of(1);
      if (flags & C.UV_UDP_REUSEADDR) sys('setsockopt', this.fd, C.SOL_SOCKET, C.SO_REUSEADDR, one, 4);
      if (flags & C.UV_UDP_REUSEPORT) sys('setsockopt', this.fd, C.SOL_SOCKET, C.SO_REUSEPORT, one, 4);
      if (v6 && flags & C.UV_UDP_IPV6ONLY) sys('setsockopt', this.fd, C.IPPROTO_IPV6, C.IPV6_V6ONLY, one, 4);
      const sa = v6 ? sa6(ip, port) : sa4(ip, port);
      return sys('bind', this.fd, sa, sa.length);
    }
    connect(ip, port) { const v6 = ip.includes(':'), e = this.fdOf(v6); if (e < 0) return e; const sa = v6 ? sa6(ip, port) : sa4(ip, port); return sys('connect', this.fd, sa, sa.length); }
    disconnect() { return sys('connect', this.fd, new Uint8Array(16), 16); }
    send(req, list, n, ...r) {
      const [port, ip, hasCb] = r.length === 3 ? r : [0, null, r[0]];
      if (this.fd < 0) return -C.EBADF;
      const data = N.join(list);
      const res = ip ? (ip.includes(':') ? sendto(this.fd, data, sa6(ip, port)) : sendto(this.fd, data, sa4(ip, port))) : sys('write', this.fd, data, data.length);
      return res < 0 ? res : res + 1;
    }
    recvStart() { if (this.fd < 0) return -C.EBADF; this.flowing = true; this.arm(); return 0; }
    recvStop() { this.flowing = false; this.arm(); return 0; }
    open(fd) { this.fd = fd; return 0; }
    getsockname(out) { return sname(this.fd, out, 0); }
    getpeername(out) { return sname(this.fd, out, 1); }
    bufferSize(size, rcv) { if (this.fd < 0) return -C.EBADF; const o = rcv ? C.SO_RCVBUF : C.SO_SNDBUF, v = new Int32Array(1); if (size > 0) sys('setsockopt', this.fd, C.SOL_SOCKET, o, Int32Array.of(size), 4); sys('getsockopt', this.fd, C.SOL_SOCKET, o, v, new Uint32Array([4])); return v[0]; }
    getSendQueueSize() { return 0; }
    getSendQueueCount() { return 0; }
    // IPv4 options; the membership and interface arguments are dotted addresses.
    setOpt(lvl, opt, v) { return this.fd < 0 ? -C.EBADF : sys('setsockopt', this.fd, lvl, opt, Int32Array.of(v), 4); }
    setBroadcast(on) { return this.setOpt(C.SOL_SOCKET, C.SO_BROADCAST, on ? 1 : 0); }
    setTTL(t) { return this.setOpt(C.IPPROTO_IP, C.IP_TTL, t); }
    setMulticastTTL(t) { return this.setOpt(C.IPPROTO_IP, C.IP_MULTICAST_TTL, t); }
    setMulticastLoopback(on) { return this.setOpt(C.IPPROTO_IP, C.IP_MULTICAST_LOOP, on ? 1 : 0); }
    setMulticastInterface(ip) { return sys('setsockopt', this.fd, C.IPPROTO_IP, C.IP_MULTICAST_IF, p4(ip) ?? new Uint8Array(4), 4); }
    membership(op, mc, iface) { if (this.fd < 0) return -C.EINVAL; const b = new Uint8Array(8); b.set(p4(mc) ?? [0, 0, 0, 0], 0); b.set(p4(iface) ?? [0, 0, 0, 0], 4); return sys('setsockopt', this.fd, C.IPPROTO_IP, op, b, 8); }
    addMembership(mc, iface) { return this.membership(C.IP_ADD_MEMBERSHIP, mc, iface); }
    dropMembership(mc, iface) { return this.membership(C.IP_DROP_MEMBERSHIP, mc, iface); }
    addSourceSpecificMembership() { return this.fd < 0 ? -C.EINVAL : -C.ENOSYS; }
    dropSourceSpecificMembership() { return this.fd < 0 ? -C.EINVAL : -C.ENOSYS; }
    close(cb) { if (this.fd >= 0) { N.watch(this.fd, 0); sys('close', this.fd); this.fd = -1; } this.flowing = false; N.later(() => cb?.call(this)); }
  }
  const sendto = (fd, data, sa) => sys('sendto', fd, data, data.length, 0, sa, sa.length);
  // The handle methods both stream and datagram handles have.
  const handleMethods = { ref() { this.refed = true; }, unref() { this.refed = false; }, hasRef() { return this.refed; }, getAsyncId() { return this.aid ??= N.nextId(); } };
  Object.assign(Stream.prototype, handleMethods);
  Object.assign(UDP.prototype, handleMethods);
  const isTTY = (fd) => sys('ioctl', fd, C.TCGETS, new Uint8Array(36)) === 0;

  const sname = (fd, out, peer) => { const a = new Uint8Array(128), l = new Uint32Array([128]), r = sys(peer ? 'getpeername' : 'getsockname', fd, a, l); if (r < 0) return r; Object.assign(out, parseSA(a)); return 0; };
  // Names: IP literals, then /etc/hosts, then one A and/or AAAA question to the first resolv.conf nameserver.
  const dnsPacket = (id, name, ty) => { const p = [id >> 8, id & 255, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0]; for (const l of name.split('.')) if (l) { const e = enc(l); p.push(e.length, ...e); } p.push(0, 0, ty, 0, 1); return Uint8Array.from(p); };
  const parseDns = (b) => {
    const u = (o) => b[o] << 8 | b[o + 1], addrs = []; let o = 12;
    const name = () => { for (;;) { const c = b[o]; if (c === 0) { o++; return; } if (c >= 192) { o += 2; return; } o += c + 1; } };
    for (let i = u(4); i > 0; i--) { name(); o += 4; }
    for (let i = u(6); i > 0; i--) { name(); const ty = u(o), at = o + 10; if (ty === 1) addrs.push([...b.subarray(at, at + 4)].join('.')); else if (ty === 28) addrs.push(f6(b.subarray(at, at + 16))); o = at + u(o + 8); }
    return { id: u(0), addrs };
  };
  // One UDP socket, one question per type; done(err, [addresses per type in the order asked]).
  const dnsQuery = (ns, name, types, done) => {
    const v6 = ns.includes(':'), fd = sock(v6 ? C.AF_INET6 : C.AF_INET, C.SOCK_DGRAM);
    if (fd < 0) return done(fd, []);
    const sa = v6 ? sa6(ns, 53) : sa4(ns, 53), res = {};
    const fin = (err) => { N.watch(fd, 0); sys('close', fd); clearTimeout(t); done(err, types.map((_, i) => res[i] ?? [])); };
    const t = N.require('timers').setTimeout(() => fin(C.UV__EAI_AGAIN), 5000);
    types.forEach((ty, i) => { const q = dnsPacket(i + 1, name, ty); sys('sendto', fd, q, q.length, 0, sa, sa.length); });
    N.watch(fd, 1, () => {
      for (;;) {
        const b = new Uint8Array(1500), a = new Uint8Array(128), l = new Uint32Array([128]), n = sys('recvfrom', fd, b, 1500, 0, a, l);
        if (n === -C.EAGAIN) return;
        if (n < 0) return fin(n);
        const r = parseDns(b.subarray(0, n)), i = r.id - 1;
        if (i >= 0 && i < types.length && !(i in res)) { res[i] = r.addrs; if (Object.keys(res).length === types.length) return fin(0); }
      }
    });
  };
  const hostsOf = (host, fam) => txt('/etc/hosts').split('\n').map((l) => l.replace(/#.*/, '').trim().split(/\s+/))
    .filter((p) => p.length > 1 && p.slice(1).some((n) => n.toLowerCase() === host.toLowerCase())).map((p) => p[0])
    .filter((ip) => fam === 0 || (fam === 6) === ip.includes(':'));
  const nameservers = () => txt('/etc/resolv.conf').split('\n').filter((l) => /^nameserver\s/.test(l)).map((l) => l.split(/\s+/)[1]);
  // queryA and queryAaaa: one question, the records as strings (ENODATA when there are none).
  const query1 = (req, name, ty) => { const ns = nameservers(); if (!ns.length) return C.UV__EAI_NONAME; dnsQuery(ns[0], name, [ty], (err, per) => N.later(() => req.oncomplete(err, err ? undefined : per[0].length ? per[0] : undefined, undefined))); return 0; };
  const getaddrinfo = (req, host, fam, hints, order) => {
    const done = (err, list) => N.later(() => req.oncomplete(err, list), req);
    if (host.length > 253 || host.split('.').some((l) => l.length > 63)) { done(C.UV__EAI_NONAME, []); return 0; }
    if (/:/.test(host) || p4(host)) { done(0, [host]); return 0; }
    const hit = hostsOf(host, fam);
    if (hit.length) { done(0, hit); return 0; }
    const ns = nameservers();
    if (!ns.length) { done(C.UV__EAI_NONAME, []); return 0; }
    const types = fam === 4 ? [1] : fam === 6 ? [28] : [1, 28];
    dnsQuery(ns[0], host, types, (err, per) => {
      const list = (order === 2 ? per.reverse() : per).flat();
      done(err || (list.length ? 0 : C.UV__EAI_NONAME), list);
    });
    return 0;
  };
  const cares = {
    ChannelWrap: class ChannelWrap { constructor() {} getServers() { return nameservers().map((ip) => [ip, 53]); } setServers() { return 0; } setLocalAddress() {} cancel() {} },
    GetAddrInfoReqWrap: class GetAddrInfoReqWrap {}, GetNameInfoReqWrap: class GetNameInfoReqWrap {}, QueryReqWrap: class QueryReqWrap {},
    getaddrinfo, getnameinfo: () => -C.ENOSYS,
    canonicalizeIP: (ip) => (p4(ip) ? ip : p6(ip) ? f6(p6(ip)) : undefined),
    convertIpv6StringToBuffer: (ip) => p6(ip) ?? null,
  };
  cares.ChannelWrap.prototype.queryA = function (req, name) { return query1(req, name, 1); };
  cares.ChannelWrap.prototype.queryAaaa = function (req, name) { return query1(req, name, 28); };
  for (const m of ['queryAny', 'queryCaa', 'queryCname', 'queryMx', 'queryNs', 'queryTxt', 'querySrv', 'queryPtr', 'queryNaptr', 'querySoa', 'getHostByAddr']) cares.ChannelWrap.prototype[m] = () => -C.ENOSYS;
  /** A handle over a JavaScript stream (js_stream_socket.js): that file sets on... and calls the rest. */
  class JSStream extends StreamBase {
    writeBytes(req, b) { this.bytesWritten += b.length; const r = this.onwrite(req, [N.require('buffer').Buffer.from(b)]); N.streamState[2] = b.length; N.streamState[3] = 1; return r; } // onwrite may write elsewhere
    shutdown(req) { return this.onshutdown(req); } readStart() { return this.onreadstart(); } readStop() { return this.onreadstop(); }
    finishWrite(req, status) { req.oncomplete(status, this, undefined); } finishShutdown(req, status) { req.oncomplete(status, this, undefined); }
    readBuffer(b) { this.give(b.length, N.u8(b)); } emitEOF() { this.give(C.UV__EOF); }
  }
  return { JSStream, Stream, TCP, Pipe, TTY, UDP, isTTY, cares, addr: { sa4, sa6, p4, p6 } };
};
const core = (N) => (N.netCore ??= build(N));

export default {
  stream_wrap: (N) => ({ ...N.K.pick(['kReadBytesOrError', 'kArrayBufferOffset', 'kBytesWritten', 'kLastWriteWasAsync']), streamBaseState: N.streamState ??= new Int32Array(5), WriteWrap: class WriteWrap {}, ShutdownWrap: class ShutdownWrap {}, LibuvStreamWrap: core(N).Stream }),
  js_stream: (N) => ({ JSStream: core(N).JSStream }),
  tcp_wrap: (N) => ({ TCP: core(N).TCP, TCPConnectWrap: class TCPConnectWrap {}, constants: N.K.pick(['SOCKET', 'SERVER', 'UV_TCP_IPV6ONLY', 'UV_TCP_REUSEPORT']) }),
  pipe_wrap: (N) => ({ Pipe: core(N).Pipe, PipeConnectWrap: class PipeConnectWrap {}, constants: N.K.pick(['SOCKET', 'SERVER', 'IPC', 'UV_READABLE', 'UV_WRITABLE']) }),
  udp_wrap: (N) => ({ UDP: core(N).UDP, SendWrap: class SendWrap {}, constants: N.K.pick(['UV_UDP_IPV6ONLY', 'UV_UDP_REUSEADDR', 'UV_UDP_REUSEPORT']) }),
  block_list: (N) => {
    const { p4, p6 } = core(N).addr, FAM = { 2: 'IPv4', 10: 'IPv6' };
    // Rules compare bytes: an address, a range (from, to) or a subnet (prefix bits); all for one family.
    const cmp = (x, y) => { for (let i = 0; i < x.length; i++) if (x[i] !== y[i]) return x[i] - y[i]; return 0; };
    const inSubnet = (x, y, bits) => { for (let i = 0; i < x.length && bits > 0; i++, bits -= 8) { const m = bits >= 8 ? 255 : 255 << (8 - bits) & 255; if ((x[i] & m) !== (y[i] & m)) return false; } return true; };
    const ipOf = (sa) => (sa.fam === 2 ? p4 : p6)(sa.address);
    class SocketAddress {
      constructor(address, port, fam, flow) { Object.assign(this, { address, port, fam, flow }); }
      detail(o) { return Object.assign(o, { address: this.address, port: this.port, family: this.fam, flowlabel: this.flow }); }
      flowlabel() { return this.flow; }
    }
    const hit = (r, sa) => {
      if (r.sa.fam !== sa.fam) return false;
      const x = ipOf(sa);
      return r.k === 'Address' ? cmp(x, ipOf(r.sa)) === 0 : r.k === 'Range' ? cmp(x, ipOf(r.a)) >= 0 && cmp(x, ipOf(r.b)) <= 0 : inSubnet(x, ipOf(r.sa), r.prefix);
    };
    class BlockList {
      rules = [];
      addAddress(sa) { this.rules.push({ k: 'Address', sa }); }
      addRange(a, b) { if (a.fam !== b.fam) return false; this.rules.push({ k: 'Range', sa: a, a, b }); return true; }
      addSubnet(sa, prefix) { this.rules.push({ k: 'Subnet', sa, prefix }); }
      check(sa) { return this.rules.some((r) => hit(r, sa)); }
      getRules() { return this.rules.map((r) => r.k === 'Range' ? `Range: ${FAM[r.a.fam]} ${r.a.address}-${r.b.address}` : r.k === 'Subnet' ? `Subnet: ${FAM[r.sa.fam]} ${r.sa.address}/${r.prefix}` : `Address: ${FAM[r.sa.fam]} ${r.sa.address}`); }
    }
    return { BlockList, SocketAddress, ...N.K.pick(['AF_INET', 'AF_INET6']) };
  },
  tty_wrap: (N) => ({ TTY: core(N).TTY, isTTY: core(N).isTTY }),
  cares_wrap: (N) => ({ ...core(N).cares, AI_ADDRCONFIG: 32, AI_ALL: 16, AI_V4MAPPED: 8, ...N.K.pick(['DNS_ORDER_VERBATIM', 'DNS_ORDER_IPV4_FIRST', 'DNS_ORDER_IPV6_FIRST']) }),
};
