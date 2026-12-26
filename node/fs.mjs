// fs: one row per call, a function that gives the result or -errno. Synchronous, by callback (FSReqCallback) and by promise are one wrapper.
export default {
  fs(N) {
    const { sys, enc, dec, C, MAC } = N, AT = C.AT_FDCWD, NOFOLLOW = C.AT_SYMLINK_NOFOLLOW, EMPTY = MAC ? 0 : C.AT_EMPTY_PATH, isDir = (s) => (s[1] & C.S_IFMT) === C.S_IFDIR, kUsePromises = Symbol('fs_use_promises_symbol'), statValues = new Float64Array(36), bigintStatValues = new BigInt64Array(36);
    const cstr = (p) => { if (typeof p === 'string') return p; return N.join([N.u8(p), [0]]); };
    const name = (b, encoding) => encoding === 'buffer' ? N.require('buffer').Buffer.from(b) : encoding && encoding !== 'utf8' ? N.require('buffer').Buffer.from(b).toString(encoding) : dec(b);
    const macStat = (path, fd, flags, big) => {
      const b = new Uint8Array(144), d = new DataView(b.buffer);
      const r = path === null ? sys('fstat64', fd, b) : sys(flags & NOFOLLOW ? 'lstat64' : 'stat64', cstr(path), b);
      if (r < 0) return r;
      if (big === undefined) return [d.getInt32(0, true), d.getUint16(4, true), 0, 0, 0, 0, 0, Number(d.getBigUint64(8, true))];
      const s64 = (o) => Number(d.getBigInt64(o, true)), u64 = (o) => Number(d.getBigUint64(o, true));
      const v = [d.getInt32(0, true), d.getUint16(4, true), d.getUint16(6, true), d.getUint32(16, true), d.getUint32(20, true), d.getInt32(24, true), d.getInt32(112, true), u64(8), s64(96), s64(104), s64(32), s64(40), s64(48), s64(56), s64(64), s64(72), s64(80), s64(88)];
      return big ? BigInt64Array.from(v, BigInt) : Float64Array.from(v);
    };
    const statx = (path, fd, flags, big) => {
      if (MAC) return macStat(path, fd, flags, big);
      const w = new Uint32Array(64), r = sys('statx', fd, path === null ? '' : cstr(path), flags, C.STATX_BASIC_STATS | C.STATX_BTIME, w); if (r < 0) return r;
      const l = (i) => w[i] + (w[i + 1] | 0) * 2 ** 32, dev = (i) => (w[i] << 8 | w[i + 1] & 255) + (w[i + 1] >> 8) * 1048576;
      const v = [dev(34), w[7] & 0xffff, w[4], w[5], w[6], dev(32), w[1], l(8), l(10), l(12), l(16), w[18], l(28), w[30], l(24), w[26], l(20), w[22]];
      return big ? BigInt64Array.from(v, BigInt) : Float64Array.from(v);
    };
    const kindOf = (path, flags) => {
      if (MAC) { const b = new Uint8Array(144), r = sys(flags & NOFOLLOW ? 'lstat64' : 'stat64', cstr(path), b); return r < 0 ? r : new DataView(b.buffer).getUint16(4, true) & C.S_IFMT; }
      const w = new Uint32Array(64), r = sys('statx', AT, cstr(path), flags, C.STATX_BASIC_STATS, w); return r < 0 ? r : w[7] & C.S_IFMT;
    };
    const pos = (p) => typeof p === 'bigint' ? Number(p) : typeof p === 'number' && p >= 0 ? p : -1;
    const rw = (op) => (fd, b, off, len = b.byteLength - off, p) => { const v = off === 0 && len === b.length ? b : new Uint8Array(b.buffer, b.byteOffset + off, len); p = pos(p); return p < 0 ? sys(op, fd, v, len) : sys(op === 'read' ? 'pread64' : 'pwrite64', fd, v, len, p); };
    const read = rw('read'), write = rw('write');
    const many = (f) => (fd, bs, p) => { let n = 0; p = pos(p); for (const b of bs) { const r = f(fd, b, 0, b.byteLength, p < 0 ? -1 : p + n); if (r < 0) return n || r; n += r; if (r < b.byteLength) break; } return n; };
    const all = (fd, b) => { for (let o = 0; o < b.length;) { const r = write(fd, b, o, b.length - o, -1); if (r < 0) return r; o += r; } return 0; };
    const ts = (a, m) => { const o = new BigInt64Array(4), put = (i, t) => { const s = Math.floor(t); o[i] = BigInt(s); o[i + 1] = BigInt(Math.round((t - s) * 1e6) * 1000); }; put(0, a); put(2, m); return o; };
    const bytesOf = (s, e) => e && !/^utf-?8$/i.test(e) ? N.require('buffer').Buffer.from(s, e) : enc(s);
    const KINDS = ['UNKNOWN', 'REG', 'DIR', 'LNK', 'FIFO', 'SOCK', 'CHR', 'BLK'].map((k) => C['DT_' + k]); // in the order of libuv's UV_DIRENT_*
    const readdir = (path, encoding, types) => {
      const fd = sys('open', cstr(path), C.O_DIRECTORY | C.O_CLOEXEC, 0); if (fd < 0) return fd;
      const all = [], b = new Uint8Array(32768), d = new DataView(b.buffer), basep = new BigInt64Array(1);
      for (;;) {
        const n = MAC ? sys('getdirentries64', fd, b, b.length, basep) : sys('getdents64', fd, b, b.length);
        if (n <= 0) { sys('close', fd); if (n < 0) return n; break; }
        for (let o = 0; o < n; o += d.getUint16(o + 16, true)) {
          const s = MAC ? b.slice(o + 21, o + 21 + d.getUint16(o + 18, true)) : (() => { let e = o + 19; while (b[e]) e++; return b.slice(o + 19, e); })();
          if (s[0] === 46 && (s.length === 1 || s[1] === 46 && s.length === 2)) continue;
          all.push([name(s, 'utf8'), s, b[o + (MAC ? 20 : 18)]]);
        }
      }
      all.sort((x, y) => x[0] < y[0] ? -1 : 1); const names = all.map((x) => encoding === undefined || encoding === 'utf8' ? x[0] : name(x[1], encoding)); // in order, as libuv gives them
      return types ? [names, all.map((x) => KINDS.indexOf(x[2]))] : names;
    };
    const link = (p) => { const b = new Uint8Array(4096), n = sys('readlink', cstr(p), b, 4096); return n < 0 ? n : b.slice(0, n); };
    const mkdir = (path, mode, recursive) => {
      if (!recursive) return sys('mkdir', cstr(path), mode);
      const p = N.require('path').resolve(typeof path === 'string' ? path : dec(path)), todo = []; let d = p;
      for (;;) { const r = sys('mkdir', d, mode); if (r === 0) { let first = d; for (const t of todo.reverse()) { const q = sys('mkdir', t, mode); if (q < 0 && q !== -C.EEXIST) return q; } return first; }
        if (r === -C.EEXIST) { const s = statx(d, AT, 0); return isDir(s) ? (todo.length ? -C.EEXIST : undefined) : todo.length ? -C.ENOTDIR : -C.EEXIST; } if (r !== -C.ENOENT) return r; todo.push(d); const up = N.require('path').dirname(d); if (up === d) return r; d = up; }
    };
    const realpath = (p, encoding) => {
      if (MAC) { const fd = sys('open', cstr(p), C.O_CLOEXEC, 0); if (fd < 0) return fd; const b = new Uint8Array(1024), r = sys('fcntl', fd, 50, b); sys('close', fd); return r < 0 ? r : name(b.subarray(0, b.indexOf(0)), encoding); }
      const fd = sys('open', cstr(p), C.O_PATH | C.O_CLOEXEC, 0); if (fd < 0) return fd; const r = link(`/proc/self/fd/${fd}`); sys('close', fd); return typeof r === 'number' ? r : name(r, encoding);
    };
    const modeOf = (m) => { if (m == null) return 0; N.require('internal/validators').validateInteger(m, 'mode', 0, 7); return m; }; // access and copyFile: three bits
    const copyFile = (a, b, mode) => { mode = modeOf(mode);
      const i = sys('open', cstr(a), C.O_CLOEXEC, 0); if (i < 0) return i; const st = statx(null, i, EMPTY); if (isDir(st)) { sys('close', i); return -C.EISDIR; }
      const o = sys('open', cstr(b), C.O_WRONLY | C.O_CREAT | C.O_CLOEXEC | (mode & C.UV_FS_COPYFILE_EXCL ? C.O_EXCL : 0), st[1] & 0o777); if (o < 0) { sys('close', i); return o; }
      const to = statx(null, o, EMPTY); let r = 0; if (to[7] !== st[7] || to[0] !== st[0]) { r = sys('ftruncate', o, 0); const buf = new Uint8Array(65536); for (let n; r >= 0 && (n = sys('read', i, buf, 65536)) !== 0;) r = n < 0 ? n : all(o, buf.subarray(0, n)); }
      sys('close', i); sys('close', o); return r < 0 ? r : 0;
    };
    // [arguments before the request, how the error names its paths, the call]
    const rows = {
      access: [2, 1, (p, m) => sys('access', cstr(p), modeOf(m))], open: [3, 1, (p, f, m) => sys('open', cstr(p), f | C.O_CLOEXEC, m)], close: [1, 0, (fd) => sys('close', fd)],
      openFileHandle: [3, 1, (p, f, m) => { const fd = sys('open', cstr(p), f | C.O_CLOEXEC, m); return fd < 0 ? fd : new FileHandle(fd); }, 'open'],
      read: [5, 0, read], readBuffers: [3, 0, many(read), 'read'], writeBuffer: [5, 0, write, 'write'], writeBuffers: [3, 0, many(write), 'write'],
      writeString: [4, 0, (fd, s, p, e) => { const b = bytesOf(s, e); return write(fd, b, 0, b.length, p); }, 'write'],
      rename: [2, 2, (a, b) => sys('rename', cstr(a), cstr(b))], link: [2, 2, (a, b) => sys('link', cstr(a), cstr(b))], symlink: [3, 2, (a, b) => sys('symlink', cstr(a), cstr(b))], copyFile: [3, 2, copyFile, 'copyfile'],
      unlink: [1, 1, (p) => sys('unlink', cstr(p))], rmdir: [1, 1, (p) => sys('rmdir', cstr(p))], mkdir: [3, 1, mkdir],
      mkdtemp: [2, 1, (p, e) => { for (;;) { const r = new Uint8Array(6); sys('getrandom', r, 6, 0); const s = (typeof p === 'string' ? p : dec(p)) + Array.from(r, (x) => 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789'[x % 62]).join(''), q = sys('mkdir', s, 0o700); if (q !== -C.EEXIST) return q < 0 ? q : name(enc(s), e); } }],
      readdir: [3, 1, readdir, 'scandir'], readlink: [2, 1, (p, e) => { const r = link(p); return typeof r === 'number' ? r : name(r, e); }], realpath: [2, 1, realpath],
      stat: [2, 1, (p, big) => statx(p, AT, 0, big)], lstat: [2, 1, (p, big) => statx(p, AT, NOFOLLOW, big)], fstat: [2, 0, (fd, big) => statx(null, fd, EMPTY, big)],
      statfs: [2, 1, (p, big) => {
        if (MAC) { const b = new Uint8Array(2168), d = new DataView(b.buffer), r = sys('statfs64', cstr(p), b); if (r < 0) return r; const u = [0n, BigInt(d.getUint32(0, true)), d.getBigUint64(8, true), d.getBigUint64(16, true), d.getBigUint64(24, true), d.getBigUint64(32, true), d.getBigUint64(40, true)]; return big ? BigInt64Array.from(u) : Float64Array.from(u, Number); }
        const b = new BigInt64Array(15), r = sys('statfs', cstr(p), b); return r < 0 ? r : big ? BigInt64Array.from([b[0], b[1], b[2], b[3], b[4], b[5], b[6]]) : Float64Array.from([b[0], b[1], b[2], b[3], b[4], b[5], b[6]], Number);
      }],
      chmod: [2, 1, (p, m) => sys('chmod', cstr(p), m)], fchmod: [2, 0, (fd, m) => sys('fchmod', fd, m)], chown: [3, 1, (p, u, g) => sys('chown', cstr(p), u, g)], lchown: [3, 1, (p, u, g) => sys('lchown', cstr(p), u, g)], fchown: [3, 0, (fd, u, g) => sys('fchown', fd, u, g)],
      utimes: [3, 1, (p, a, m) => sys('utimensat', AT, cstr(p), ts(a, m), 0), 'utime'], lutimes: [3, 1, (p, a, m) => sys('utimensat', AT, cstr(p), ts(a, m), NOFOLLOW), 'lutime'], futimes: [3, 0, (fd, a, m) => sys('utimensat', fd, 0, ts(a, m), 0), 'futime'],
      ftruncate: [2, 0, (fd, n) => sys('ftruncate', fd, n)], fsync: [1, 0, (fd) => sys('fsync', fd)], fdatasync: [1, 0, (fd) => sys('fdatasync', fd)],
    };
    const VOID = /^(access|close|rename|link|symlink|copyFile|unlink|rmdir|f?chmod|[fl]?chown|[fl]?utimes|ftruncate|fsync|fdatasync)$/;
    const o = { kUsePromises, statValues, bigintStatValues, kFsStatsFieldsNumber: 18, FSReqCallback: class FSReqCallback { constructor(big) { this.bigint = big; } } };
    for (const k in rows) {
      const [n, paths, f, as = k] = rows[k], none = VOID.test(k), adds = /^(open|write|rename|link|symlink|copy|cp)/.test(k), stats = /^l?stat$/.test(k), fail = (r, a) => N.err(r, as, paths ? a[0] : null, paths === 2 ? a[1] : null), isErr = (r) => typeof r === 'number' && r < 0;
      o[k] = (...a) => {
        if (!paths && !(typeof a[0] === 'number' && a[0] >= 0 && a[0] === (a[0] | 0))) N.require('internal/validators').validateInt32(a[0], 'fd', 0);
        if (adds) N.scopes.clear();
        const req = a[n]; // no row's function takes more than its N arguments
        if (req === kUsePromises) return new Promise((ok, no) => { const r = f(a[0], a[1], a[2], a[3], a[4]); N.later(() => isErr(r) ? no(fail(r, a)) : ok(none ? undefined : r)); });
        if (req && typeof req === 'object') { const r = f(a[0], a[1], a[2], a[3], a[4]); N.later(() => { isErr(r) ? req.oncomplete(fail(r, a)) : none ? req.oncomplete(null) : req.oncomplete(null, r); }, req); return; }
        const r = f(a[0], a[1], a[2], a[3], a[4]);
        if (!isErr(r)) return none ? undefined : r;
        const last = a[n + 1]; if (stats && last === false && (r === -C.ENOENT || r === -C.ENOTDIR) || k === 'fstat' && last === true) return undefined;
        if (last && typeof last === 'object') { last.errno = r; last.code = N.uv[r][0]; last.syscall = as; return undefined; }
        throw fail(r, a);
      };
    }
    class FileHandle {
      constructor(fd, offset = -1, length = -1) { Object.assign(this, { fd, offset, length }); } getAsyncId() { return 0; } releaseFD() { const f = this.fd; this.fd = -1; return f; } onread() {}
      close() { const r = sys('close', this.fd); this.fd = -1; return new Promise((ok, no) => N.later(() => r < 0 ? no(N.err(r, 'close')) : ok())); }
    }
    const slurp = (p, flags) => { const own = typeof p !== 'number', fd = own ? sys('open', cstr(p), flags | C.O_CLOEXEC, 0o666) : p; if (fd < 0) throw N.err(fd, 'open', p); const b = N.readAll(fd, N.page()); if (own) sys('close', fd); if (typeof b === 'number') throw N.err(b, 'read'); return dec(b); };
    return Object.assign(o, {
      FileHandle, readFileUtf8: slurp, existsSync: (p) => sys('access', cstr(p), 0) === 0,
      writeFileUtf8(p, data, flag, mode) { const own = typeof p !== 'number', fd = own ? sys('open', cstr(p), flag | C.O_CLOEXEC, mode) : p; if (fd < 0) throw N.err(fd, 'open', p); const r = all(fd, enc(data)); if (own) sys('close', fd); if (r < 0) throw N.err(r, 'write'); },
      linkKind: (p) => kindOf(p, NOFOLLOW),
      internalModuleStat(...a) { const k = kindOf(a[a.length - 1], 0); return k < 0 ? k : k === C.S_IFDIR ? 1 : 0; },
      getFormatOfExtensionlessFile(p) { return +N.require('fs').readFileSync(p).subarray(0, 4).equals(Uint8Array.of(0, 97, 115, 109)); },
      rmSync(p, tries, recursive, delay) { const go = (q) => { const s = statx(q, AT, NOFOLLOW); if (typeof s === 'number') return s; if (!isDir(s)) return sys('unlink', cstr(q)); for (const f of readdir(q, 'utf8', false)) { const r = go(q + '/' + f); if (r < 0) return r; } return sys('rmdir', cstr(q)); }; const r = go(typeof p === 'string' ? p : dec(p)); if (r < 0 && r !== -C.ENOENT) throw N.err(r, 'rm', p); },
      // What Node does in C++ for cpSync. A directory goes through its JS way, which is there for copies with a filter.
      cpSyncCheckPaths(src, dest, dereference, recursive) {
        const fs = N.require('fs'), { dirname, resolve } = N.require('path'), stat = (p) => (dereference ? fs.statSync : fs.lstatSync)(p, { throwIfNoEntry: false });
        const a = stat(src), b = stat(dest), no = (code, text) => { throw N.fault(code, text); }, same = (x, y) => x && y && x.ino === y.ino && x.dev === y.dev;
        if (!a) throw N.err(-C.ENOENT, 'cp', src, dest);
        if (same(a, b)) no('ERR_FS_CP_EINVAL', 'src and dest cannot be the same');
        const dir = a.isDirectory();
        if (b && dir && !b.isDirectory()) no('ERR_FS_CP_DIR_TO_NON_DIR', `Cannot overwrite non-directory ${dest} with directory ${src}`);
        if (b && !dir && b.isDirectory()) no('ERR_FS_CP_NON_DIR_TO_DIR', `Cannot overwrite directory ${dest} with non-directory ${src}`);
        if (dir) for (let d = resolve(dest), up; (up = dirname(d)) !== d; d = up) if (same(a, fs.statSync(up, { throwIfNoEntry: false }))) no('ERR_FS_CP_EINVAL', `Cannot copy ${src} to a subdirectory of self ${dest}`);
        if (dir && !recursive) no('ERR_FS_EISDIR', `Recursive option not enabled, cannot copy a directory: ${src}`);
        if (a.isSocket()) no('ERR_FS_CP_SOCKET', `Cannot copy a socket file: ${dest}`);
        if (a.isFIFO()) no('ERR_FS_CP_FIFO_PIPE', `Cannot copy a FIFO pipe: ${dest}`);
        fs.mkdirSync(dirname(resolve(dest)), { recursive: true });
      },
      cpSyncOverrideFile(src, dest, mode, preserve) { const fs = N.require('fs'), s = fs.statSync(src); fs.unlinkSync(dest); fs.copyFileSync(src, dest, mode); if (preserve) fs.utimesSync(dest, s.atime, s.mtime); },
      // A link to a file that is there already is put anew.
      cpSyncCopyDir(src, dest, force, dereference, errorOnExist, verbatimSymlinks, preserveTimestamps) { N.require('internal/fs/cp/cp-sync').cpSyncFn(src, dest, { force, dereference, errorOnExist, verbatimSymlinks, preserveTimestamps, recursive: true, mode: 0, filter: (a, b) => { const fs = N.require('fs'), link = (p) => fs.lstatSync(p, { throwIfNoEntry: false })?.isSymbolicLink(); if (link(b) && link(a) && !fs.statSync(b, { throwIfNoEntry: false })?.isDirectory()) fs.unlinkSync(b); return true; } }); },
      getFormatOfExtensionlessFile: () => 0,
      legacyMainResolve(url, main, base) { const p = N.require('path'), dir = url, t = ['', '.js', '.json', '.node', '/index.js', '/index.json', '/index.node']; for (let i = main ? 0 : 7; i < 10; i++) if (o.internalModuleStat(i < 7 ? p.join(dir, main + t[i]) : p.join(dir, 'index' + t[i - 6])) === 0) return i; const { ERR_MODULE_NOT_FOUND: E } = N.require('internal/errors').codes; throw new E(dir, base, 'package'); },
    });
  },
  fs_dir: (N) => ({
    opendir(path, encoding, req) { const fs = N.binding('fs'), go = () => { let l; try { l = fs.readdir(path, encoding, true); } catch (e) { e.syscall = 'opendir'; e.message = e.message.replace('scandir', 'opendir'); throw e; } let i = 0; return { read(_, n, rq) { const out = []; while (out.length < 2 * n && i < l[0].length) out.push(l[0][i], l[1][i++]); const r = out.length ? out : null; if (rq) N.later(() => rq.oncomplete(null, r)); else return r; }, close(rq) { if (rq) N.later(() => rq.oncomplete(null)); } }; }; if (!req) return go(); let r, e = null; try { r = go(); } catch (x) { e = x; } N.later(() => e ? req.oncomplete(e) : req.oncomplete(null, r)); },
    opendirSync(path) { return this.opendir(path, 'utf8'); },
  }),
};
