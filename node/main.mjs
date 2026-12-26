// Node's own lib/ on Quench: `quench node/main.mjs APP.js [ARGS]`. Every binding below is JS over one system call, $262.call.
const H = $262, nop = () => {};
// In development this file is an argument; the image is built at the root of the tree.
const MAC = globalThis.process?.platform === 'darwin', ARCH = globalThis.process?.arch ?? 'x64', ARCH_GNU = ARCH === 'arm64' ? 'aarch64' : 'x86_64';
const dev = H.read('/proc/self/cmdline')?.split('\0').find((a) => a.endsWith('node/main.mjs')), HERE = dev?.slice(0, -8) ?? 'node/', NODE = (dev?.slice(0, -13) ?? '') + 'tests/node/';
// Node's files by module name. A program carries them packed: a text is unpacked when its module is compiled, and is not kept.
const text = {}, file = (id, f) => { const t = H.own(NODE + f); if (t) Object.defineProperty(text, id, { get: () => H.own(NODE + f), enumerable: true, configurable: true }); return t; };
const deps = [];
(function walk(at) { for (const f of H.list(NODE + 'lib/' + at)) if (f.endsWith('.js')) deps.push(...file(at + f.slice(0, -3), 'lib/' + at + f).matchAll(/'internal\/(deps\/[\w/.-]+)'/g)); else if (!f.includes('.')) walk(at + f + '/'); })('');
for (const [, id] of deps) if (!('internal/' + id in text)) file('internal/' + id, id + '.js');
const SDK = MAC ? ['/Library/Developer/CommandLineTools/SDKs/MacOSX.sdk/usr/include', '/Applications/Xcode.app/Contents/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk/usr/include', ...(H.list('/Applications') ?? []).filter((n) => n.startsWith('Xcode')).map((n) => `/Applications/${n}/Contents/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk/usr/include`)].find((d) => H.read(d + '/sys/errno.h')) ?? '' : '';
const K = (await import('./facts.mjs')).default((f) => H.read(f[0] === '/' ? f : NODE + f), ARCH_GNU, H.list(HERE).filter((f) => f.endsWith('.mjs')).map((f) => H.read(HERE + f)).join('\n'), SDK);
const SYS = {}, N = { K, H, MAC, ARCH, ids: Object.keys(text), nop, privateSymbols: 0, primordials: {} };
/** O, which asks MISS for a name it does not have. The proxy stands behind the object, so a name it has is read as of any object. */
const lazy = (miss, o = {}) => Object.setPrototypeOf(o, new Proxy(Object.getPrototypeOf(o) ?? Object.create(null), { get(t, k, self) { const v = Reflect.get(t, k, self); return v !== undefined || typeof k === 'symbol' || k in t ? v : miss(k, o); } }));
/** The system call NAME: its result, or -errno. Strings go as C strings, typed arrays as pointers, arrays of strings as NULL-ended vectors. */
const errno = () => -new Int32Array(N.mem(N.c('__error'), 4).buffer)[0];
const macSys = {
  exit_group: (c) => N.sys('exit', c), pread64: (fd, b, n, off) => N.sys('pread', fd, b, n, off), pwrite64: (fd, b, n, off) => N.sys('pwrite', fd, b, n, off),
  clock_gettime: (id, spec) => { const r = N.c('clock_gettime', id === 1 ? 6 : id, spec); return r < 0 ? errno() : r; },
  getcwd: (b, n) => N.c('getcwd', b, n) ? b.indexOf(0) + 1 : errno(),
  fork: () => { const r = N.c('fork'); return r < 0 ? errno() : r; },
  pipe2: (ef, f) => { const r = N.c('pipe', ef); if (r < 0) return errno(); if (f & C.O_CLOEXEC) { N.sys('fcntl', ef[0], 2, 1); N.sys('fcntl', ef[1], 2, 1); } return r; },
  getrandom: (b, n) => N.sys('getentropy', b, n),
  rt_sigprocmask: (how, set, old) => { const r = N.c('sigprocmask', how, set, old); return r < 0 ? errno() : r; },
  tgkill: (pid, tid, sig) => N.sys('kill', pid, sig),
  utimensat: (fd, p, ts, f) => { const r = N.c('utimensat', fd, p, ts, f); return r < 0 ? errno() : r; },
  ioctl: (fd, req, arg) => H.call(SYS.ioctl ??= K.constant('SYS_ioctl'), fd, req, arg),
  pidfd_open: (pid) => {
    const kq = N.c('kqueue');
    if (kq < 0) return errno();
    N.sys('fcntl', kq, 2, 1);
    const ev = new Uint8Array(32), dv = new DataView(ev.buffer);
    dv.setBigUint64(0, BigInt(pid), true);
    dv.setInt16(8, -5, true);
    dv.setUint16(10, 0x0011, true);
    dv.setUint32(12, 0x80000000, true);
    if (N.c('kevent', kq, ev, 1, 0, 0, 0) < 0) {
      const e = errno();
      N.sys('close', kq);
      if (e === -3) { const p = new Int32Array(2); N.sys('pipe2', p, C.O_CLOEXEC); N.sys('close', p[1]); return p[0]; }
      return e;
    }
    return kq;
  },
};
let bootSys;
N.sys = (name, a, b, c, d, e, f) => { if (bootSys) return bootSys(name); if (MAC && macSys[name]) return macSys[name](a, b, c, d, e, f); const n = SYS[name] ??= MAC ? K.constant('SYS_' + name) : K.constant('__NR_' + name); return d === undefined && e === undefined ? H.call(n, a, b, c) : H.call(n, a, b, c, d, e, f); };
/** The address of the C function NAME of a loaded library, 0 for none; a call of it; and the address of a view's first byte. */
const found = {}; N.at = (name) => found[name] ??= H.call(-1, name); N.c = (name, ...a) => { const at = N.at(name); if (!at) throw Object.assign(new Error(`This system has no C function ${name}`), { code: 'ERR_FEATURE_UNAVAILABLE_ON_PLATFORM' }); return H.call(at, ...a); }; N.addr = (view) => N.c('memcpy', view, view, 0);
/** L.NAME(...args) calls the C function NAME of the system's libraries FILES, which the dynamic loader opens at the first use, before READY. Arguments go as in N.sys; a list is an array of words. A 32-bit result is an int. */
const macLib = (so) => { const m = /^(.+)\.so\.(\d+)$/.exec(so); if (!m) return [so]; const d = `${m[1]}.${m[2]}.dylib`; return [d, `/usr/lib/${d}`, `/opt/homebrew/lib/${d}`, `/usr/local/lib/${d}`, `/opt/homebrew/opt/openssl@3/lib/${d}`, `/usr/local/opt/openssl@3/lib/${d}`]; };
N.library = (files, need, ready) => { let loaded; const { RTLD_NOW, RTLD_GLOBAL } = K.constants.os.dlopen, L = lazy((f) => L[f] = (...a) => {
  if (!loaded) { for (const so of files) if (!(MAC ? macLib(so) : [so]).some((p) => N.c('dlopen', p, RTLD_NOW | RTLD_GLOBAL))) throw Object.assign(new Error(`Cannot load ${so}: ${need}`), { code: 'ERR_FEATURE_UNAVAILABLE_ON_PLATFORM' }); loaded = true; ready?.(); }
  if (a.length && a[0] === undefined) throw new TypeError('Illegal invocation');
  const p = N.at(f); if (!p) throw new Error(`${files.at(-1)} has no ${f}`);
  const r = H.call(p, ...a); return r > 0x7fffffff && r <= 0xffffffff ? r | 0 : r;
}); return L; };
/** N bytes at the address P, and the C string there. */
N.mem = (p, n) => { const b = new Uint8Array(n); if (n) N.c('memcpy', b, p, n); return b; }; N.cstr = (p) => p ? N.dec(N.mem(p, N.c('strlen', p))) : undefined;
N.uv = K.uv;
/** The constant NAME of the system's or a library's headers: `N.C.O_CLOEXEC`. */
const C = N.C = lazy((k, o) => { const v = K.constant(k); if (v === undefined) throw new Error('no header defines ' + k); return o[k] = v; });
/** UTF-8 bytes of a string, and back (a bad sequence becomes U+FFFD). */
N.enc = (s) => { s = String(s).toWellFormed(); return H.bytes(new Uint8Array(H.size(s)), s); };
N.dec = (b, a = 0, z = b.length) => H.text(N.part(b, a, z));
/** B from A to Z, which is B itself when that is all of it: a view costs more than the few bytes most calls read. */
N.part = (b, a, z) => a === 0 && z === b.length ? b : b.subarray(a, z);
/** The bytes of any view or buffer, never a Buffer, whose slice() shares memory; many byte arrays as one. */
N.u8 = (v) => ArrayBuffer.isView(v) ? new Uint8Array(v.buffer, v.byteOffset, v.byteLength) : new Uint8Array(v);
/** The two ends of a unix stream socket, for a pipe that goes both ways; and FD, made non-blocking or, when not ON, blocking. */
N.pair = () => { const p = new Int32Array(2); if (MAC) { N.sys('socketpair', 1, 1, 0, p); N.sys('fcntl', p[0], 2, 1); N.sys('fcntl', p[1], 2, 1); } else N.sys('socketpair', 1, 1 | C.O_CLOEXEC, 0, p); return p; };
N.nonblock = (fd, on = true) => { const f = N.sys('fcntl', fd, C.F_GETFL, 0); N.sys('fcntl', fd, C.F_SETFL, on ? f | C.O_NONBLOCK : f & ~C.O_NONBLOCK); return fd; };
N.join = (parts) => { const r = new Uint8Array(parts.reduce((n, p) => n + p.length, 0)); let o = 0; for (const p of parts) { r.set(p, o); o += p.length; } return r; };
/** All that is left to read in FD, or -errno: once B is full, the room for the rest is taken at once. What is decoded at once is read into the one N.page(). */
N.page = () => N.held ??= new Uint8Array(65536);
N.readAll = (fd, b = new Uint8Array(16384)) => {
  let size = 0;
  for (let n; (n = N.sys('read', fd, b.subarray(size), b.length - size)) !== 0;) {
    if (n < 0) return n; size += n; if (size < b.length) continue;
    const at = N.sys('lseek', fd, 0, 1), rest = at < 0 ? 0 : N.sys('lseek', fd, 0, 2) - at; if (at >= 0) N.sys('lseek', fd, at, 0);
    const c = new Uint8Array(rest > 0 ? size + rest + 1 : size * 4); c.set(b); b = c;
  }
  return b.subarray(0, size);
};
/** Node's encodings by number; the number of a name; the bytes of the string S in one of them, and the text of bytes. */
N.encodings = ['ascii', 'utf8', 'base64', 'utf16le', 'latin1', 'hex', 'buffer', 'base64url'];
N.encoding = (name) => N.encodings.indexOf(N.require('internal/util').normalizeEncoding(name));
N.bytes = (s, e) => {
  switch (e) {
    case 1: return N.enc(s);
    case 2: case 7: { if (e === 2) try { return Uint8Array.fromBase64(s); } catch {} s = s.split('=', 1)[0].replace(/[^\w+/-]/g, '').replaceAll('_', '/').replaceAll('-', '+'); return Uint8Array.fromBase64(s.length % 4 === 1 ? s.slice(0, -1) : s); }
    case 5: { const n = s.search(/[^\da-f]/i); return Uint8Array.fromHex(s.slice(0, (n < 0 ? s.length : n) & ~1)); }
    default: { if (e !== 3 && H.size(s) === s.length) return N.enc(s); const b = new (e === 3 ? Uint16Array : Uint8Array)(s.length); for (let i = 0; i < s.length; i++) b[i] = s.charCodeAt(i); return N.u8(b); }
  }
};
N.text = (b, e, a = 0, z = b.length) => {
  b = N.part(N.u8(b), a, z);
  switch (e) {
    case 1: return N.dec(b);
    case 2: case 7: return b.toBase64({ alphabet: e === 7 ? 'base64url' : 'base64', omitPadding: e === 7 });
    case 5: return b.toHex();
    default: {
      if (e === 3) b = new Uint16Array(b.slice(0, b.length & ~1).buffer); else return H.text(e === 0 ? b.map((c) => c & 127) : b, 1);
      let s = ''; for (let i = 0; i < b.length; i += 4096) s += String.fromCharCode(...b.subarray(i, i + 4096)); return s;
    }
  }
};
/** The error with a CODE that Node's C++ throws: its class and its usual text are in node_errors.h. */
N.fault = (code, text = K.faultTexts[code]) => Object.assign(new (globalThis[K.faults[code]] ?? Error)(text), { code });
/** The error libuv would make: ENO is -errno. */
N.err = (eno, syscall, path, dest) => {
  const [code, msg] = K.uv[eno] ?? ['UNKNOWN', 'unknown error'], p = (x) => typeof x === 'string' ? x : N.dec(x);
  const e = new Error(`${code}: ${msg}, ${syscall}${path != null ? ` '${p(path)}'` : ''}${dest != null ? ` -> '${p(dest)}'` : ''}`);
  Object.assign(e, { errno: eno, code, syscall }); if (path != null) e.path = p(path); if (dest != null) e.dest = p(dest); return e;
};
// The event loop. later(f): f runs in the next turn and keeps the process alive. watch(fd, events, f): f(revents) when poll(2) reports the fd.
/** The package.json that holds for the files of a folder, until something may have made a nearer one: a file call that adds a file, a child, or the next turn. */
N.scopes = new Map();
const loop = N.loop = { due: 0, jobs: Infinity, timerRef: false, later: [], fds: new Map(), closing: [] };
/** F in the AsyncLocalStorage values of now; a request's callback also runs under its async hooks, a handle's always in the values of its first watch. */
const bound = (f, req, home = { frame: N.boot.frame }) => { const g = N.hooked?.(f, req) ?? f; return (...a) => { const was = N.boot.frame; N.boot.frame = home.frame; try { return g(...a); } finally { N.boot.frame = was; } }; }, homes = new WeakMap();
N.later = (f, req) => { loop.later.push(bound(f, req)); };
N.watch = (fd, events, f, handle) => { if (!events) { loop.fds.delete(fd); return; } if (handle && !homes.has(handle)) homes.set(handle, { frame: N.boot.frame }); loop.fds.set(fd, { fd, events, f: bound(f, undefined, homes.get(handle)), handle }); };
const spec = new Uint32Array(4); N.now = () => { N.sys('clock_gettime', MAC ? 6 : C.CLOCK_MONOTONIC, spec); return (spec[0] + spec[1] * 2 ** 32) * 1e3 + spec[2] / 1e6; };
N.t0 = 0; let at = 0; N.tick = () => at = Math.floor(N.now() - N.t0);
/** Runs F as libuv's callbacks run: errors go to process 'uncaughtException', then ticks and microtasks are drained. */
N.enter = (f, ...a) => { let r; try { r = f(...a); } catch (e) { N.fatal(e, false); } N.drain(); return r; };
N.drain = () => {
  for (let i = 0; i < 1e6; i++) try {
    if (!(N.tickInfo[0] || N.micro()) && !N.tickInfo[0] && !N.tickInfo[1]) return;
    N.onTick();
  } catch (e) { N.fatal(e, false); }
};
/** Runs the microtasks and tells Node which promises they left rejected, and which of those told before are handled by now; how many. */
let told = [];
N.micro = () => { const f = N.boot.frame, ms = H.jobs(); loop.jobs = ms < 0 ? Infinity : N.now() - N.t0 + ms; N.boot.frame = f; let n = 0; for (const p of H.rejected()) { const [, why, handled] = H.promise(p); if (!handled) { try { if (why instanceof Error) why.stack; } catch {} N.onReject(0, p, why); // read once, the stack is the error's own, which Node asks for
      n++; told.push(p); } } told = told.filter((p) => { const late = H.promise(p)[2]; if (late) { N.onReject(1, p); n++; } return !late; }); return n; };
N.fatal = (e, fromPromise) => {
  let ok = false, code = 0; try { ok = N.process._fatalException ? N.process._fatalException(e, fromPromise) : false; } catch (e2) { e = e2; code = 7; }
  if (ok) return; N.sys('write', 2, ...((b) => [b, b.length])(N.enc(`Uncaught:\n${N.show(e)}\n`))); N.exit(code || N.process.exitCode || 1);
};
N.show = (e) => { try { return N.require('internal/util/inspect').inspect(e); } catch { return String(e?.stack ?? e); } };
N.exit = (c) => { const { ending } = N; if (ending) { N.ending = false; N.micro(); } if (ending || N.worker) N.unload?.(); N.flush?.(); N.cooked?.(); N.sys('exit_group', c | 0); };
const alive = () => loop.later.length || loop.closing.length || (loop.due && loop.timerRef) || N.immediateInfo[1] || [...loop.fds.values()].some((w) => w.handle?.refed !== false);
N.run = () => {
  while (alive()) {
    N.tick();
    if (loop.due && at >= loop.due) { loop.due = 0; N.enter(() => { let next; for (;;) try { next = N.onTimers(at); break; } catch (e) { N.fatal(e, false); } if (next) { loop.timerRef = next > 0; loop.due = Math.max(1, Math.abs(next)); } }); } // set before the drain, whose jobs may ask for an earlier one
    N.scopes.clear(); for (const f of loop.later.splice(0)) N.enter(f);
    const ws = [...loop.fds.values()], idle = !loop.later.length && !loop.closing.length && !N.immediateInfo[0];
    const next = Math.min(loop.due || Infinity, loop.jobs), wait = !idle || !alive() ? 0 : next < Infinity ? Math.max(0, Math.ceil(next - Math.floor(N.now() - N.t0))) : -1;
    if (ws.length || wait > 0) {
      const p = new Int32Array(ws.length * 2 || 2); ws.forEach((w, i) => { p[2 * i] = w.fd; p[2 * i + 1] = w.events; });
      if (N.sys('poll', p, ws.length, wait) > 0) { N.tick(); ws.forEach((w, i) => { const got = p[2 * i + 1] >> 16; if (got && loop.fds.get(w.fd) === w) N.enter(w.f, got); }); }
    }
    if (N.now() - N.t0 >= loop.jobs) N.drain(); // a timed Atomics.waitAsync is over
    if (N.immediateInfo[0]) do N.enter(N.onImmediate); while (N.immediateInfo[2]); // what a thrown error left undone
    for (const f of loop.closing.splice(0)) N.enter(f);
  }
};
// Bindings: each file gives { name: (N) => object }; a binding is what all files give for its name.
const { FIXED } = await import('./base.mjs'), made = {}, make = {}, files = ['base', 'fs', 'net', 'http', 'proc', 'buffer', 'url', 'crypto', 'tls', 'zlib', 'message', 'bits', 'napi', 'http2', 'vm', 'wasi'];
let lateMade;
for (const f of files) for (const [n, g] of Object.entries((await import('./' + f + '.mjs')).default)) (make[n] ??= []).push(g);
const missing = N.missing = new Set();
const open = (n, o) => lazy((k) => { missing.add(n + '.' + k); }, o);
// Files that make a binding together each add their own names to it.
const join = (n, [o = {}, ...more]) => { for (const m of more) for (const [k, d] of Object.entries(Object.getOwnPropertyDescriptors(m))) { if (Object.hasOwn(o, k)) throw new Error(`${n}.${k} is made twice`); Object.defineProperty(o, k, d); } return o; };
N.binding = (n) => lateMade?.[n] ?? made[n] ?? ((lateMade ??= made)[n] = (make[n] || missing.add(n), open(n, join(n, (make[n] ?? []).map((g) => g(N))))));
// Bootstrap, in the order of node's src/node_realm.cc.
const lazySymbols = (make = Symbol) => lazy((k, o) => o[k] = make(k));
// V8's private symbols show nowhere: what one holds is kept beside the object.
const hidden = (k) => { const s = Symbol(k), held = new WeakMap(); Object.defineProperty(Object.prototype, s, { __proto__: null, get() { return held.get(this); }, set(value) { held.set(this, value); }, configurable: true }); return s; };
N.privateSymbols = lazySymbols(hidden); N.isolateSymbols = lazySymbols(); N.ex = {};
const P = N.primordials, std = ['exports', 'require', 'module', 'process', 'internalBinding', 'primordials'];
const compiled = {}; let late; const compile = N.compile = (id) => compiled[id] ?? ((late ??= compiled)[id] ??= H.compile('<node>', `function (${(/^internal\/per_context\//.test(id) ? ['exports', 'primordials', 'privateSymbols', 'perIsolateSymbols'] : id === 'internal/bootstrap/realm' ? ['process', 'getLinkedBinding', 'getInternalBinding', 'primordials'] : /^internal\/(main|bootstrap)\//.test(id) ? ['process', 'require', 'internalBinding', 'primordials'] : std)}) {${text[id]}\n${more[id] ?? ''}}`));
N.loading = []; const where = N.where = () => N.loading.at(-1) ?? process.mainModule?.filename ?? process.argv[1] ?? 'node:internal';
class CallSite { // no frames in Quench: every call site is the CommonJS module being loaded, else the main file
  #file; constructor(file = where()) { this.#file = file; } getFileName() { return this.#file; } getScriptNameOrSourceURL() { return this.#file; } toString() { return `<anonymous> (${this.#file}:1:1)`; }
}
for (const [v, names] of [[1, 'getLineNumber getColumnNumber getEnclosingLineNumber getEnclosingColumnNumber'], [0, 'getPosition'], [null, 'getFunctionName getMethodName getTypeName getPromiseIndex'], [undefined, 'getThis getFunction getEvalOrigin'], ['', 'getScriptHash'], [false, 'isAsync isConstructor isEval isNative isPromiseAll isToplevel']])
  for (const k of names.split(' ')) Object.defineProperty(CallSite.prototype, k, { __proto__: null, value: { [k]() { return v; } }[k], writable: true, configurable: true });
Error.stackTraceLimit = 10; let via;
// Agents (agent-base, in npm and every proxy agent) tell https from http by a frame of node:https in the stack.
/** What the steps before a program asked when they ran in the image: the options, each with its answer, and names in the environment, where none was. */
N.usual = { options: [], env: [], given: false, holds() { for (const k of this.env) if (k in N.env) return false; if (this.given) for (const [k, v] of this.options) if (N.options[k] !== v) return false; return true; } };
N.framed = (o) => { for (const k of ['get', 'request']) { const f = o[k]; Object.defineProperty(o[k] = function(...a) { const was = via; via = new CallSite('node:https'); try { return f.apply(this, a); } finally { via = was; } }, 'name', { value: k }); } };
// What Node walks through step by step is asked in one go first: a path that is clean already, and the real path of a file that is there.
const more = {
// The engine reads types itself, by the file's name: the loader gives it the text as it is.
'internal/modules/esm/formats': "\nextensionFormatMap['.tsx'] = 'module-typescript';",
path: `
{ const walk = normalizeString, { StringPrototypeIncludes: has, StringPrototypeEndsWith: ends, StringPrototypeSplit: split, ArrayPrototypeJoin: join, ArrayPrototypePush: push, ArrayPrototypePop: pop } = primordials;
  const dots = (p) => p[0] === '.' || has(p, '/.') && (has(p, '/./') || has(p, '/../') || ends(p, '/.') || ends(p, '/..'));
  const steps = (parts, up) => { const r = []; for (let i = 0; i < parts.length; i++) { const s = parts[i]; if (s === '..' ? r.length ? r[r.length - 1] === '..' : true : false) { if (up) push(r, s); } else if (s === '..') pop(r); else if (s !== '' && s !== '.') push(r, s); } return join(r, '/'); };
  normalizeString = (p, up, sep, is) => sep !== '/' ? walk(p, up, sep, is) : dots(p) || has(p, '//') ? steps(split(p, '/'), up) : StringPrototypeSlice(p, p[0] === '/' ? 1 : 0, p.length > 1 && p[p.length - 1] === '/' ? -1 : undefined); }`,
fs: `
{ const walk = fs.realpathSync, { native } = walk; fs.realpathSync = Object.assign(function realpathSync(p, options) { if (typeof p === 'string' && typeof options !== 'string' && !options?.encoding) try { return native(pathModule.resolve(p)); } catch {} return walk(p, options); }, { native }); }`,
'internal/modules/package_json_reader': '\nconst walked = findParentPackageJSON; findParentPackageJSON = (f) => modulesBinding.parent(f, walked);',
'internal/modules/cjs/loader': `
{ const { Module } = module.exports, resolve = Module._resolveFilename, find = Module._findPath, { found } = internalBinding('modules');
  Module._resolveFilename = function(request, parent, isMain, options) { return !isMain && options == null && parent?.id && parent.filename && Module._findPath === find && found(parent.filename, request, ObjectKeys(Module._extensions)) || ReflectApply(resolve, this, arguments); };
  const sync = Module.syncBuiltinESMExports; Module.syncBuiltinESMExports = function syncBuiltinESMExports() { internalBinding('module_wrap').syncBuiltins(); sync(); }; }`,
'internal/modules/run_main': `
{ const { mainModule, runModule } = internalBinding('module_wrap'), { entry_point_module_private_symbol } = internalBinding('util').privateSymbols, any = executeUserEntryPoint;
  module.exports.executeUserEntryPoint = function executeUserEntryPoint(main = process.argv[1]) {
    const url = mainModule(main); if (url === undefined) return any(main);
    process.mainModule = undefined; require('internal/modules/helpers').setHasStartedUserESMExecution();
    globalThis[entry_point_module_private_symbol] = { url };
    globalThis[entry_point_promise_private_symbol] = (async () => {
      try { await undefined; await runModule(url); } catch (err) { if (hasUncaughtExceptionCaptureCallback()) process._fatalException(err); else triggerUncaughtException(err, true); }
    })();
  }; }`,
// This one export would load the worker module, which keeps for good whether this is the main thread.
util: "\nObjectDefineProperty(module.exports, 'setTraceSigInt', { __proto__: null, value: function setTraceSigInt(on) { require('internal/util/trace_sigint').setTraceSigInt(on); }, enumerable: true, writable: true, configurable: true });",
// What Node does before a program, done in the image for the usual case. AHEAD runs Node's own steps once and keeps what they changed; a start for which all they asked is as it was then has only to do
// what is of its own run: its arguments, its folders. For any other start the changes are taken back and all of it runs.
'internal/process/pre_execution': `
{ const { usual } = internalBinding('util'), full = prepareExecution, sqlite = setupSQLite, { Module } = require('internal/modules/cjs/loader'), paths = Module._initPaths, all = [globalThis, process];
  const { ArrayPrototypeForEach: each, ObjectGetOwnPropertyDescriptor: own, ObjectGetOwnPropertyDescriptors: owns, ReflectOwnKeys: keys } = primordials, changed = [];
  usual.ahead = () => {
    const was = all.map(owns); setupSQLite = Module._initPaths = () => {};
    const { isBuildingSnapshotBuffer: now } = internalBinding('mksnapshot'); now[0] = 1; full({ expandArgv1: true, initializeModules: true, isMainThread: true }); now[0] = 0;
    setupSQLite = sqlite; Module._initPaths = paths; require('internal/console/constructor').initializeGlobalConsole = () => {};
    each(all, (o, i) => each(keys({ ...was[i], ...owns(o) }), (k) => { const a = was[i][k], b = own(o, k); if (a?.value !== b?.value || a?.get !== b?.get || !a !== !b) changed.push([o, k, a]); }));
  };
  prepareExecution = (o) => {
    if (o.isMainThread && o.initializeModules && usual.holds()) { refreshRuntimeOptions(); addReadOnlyProcessAlias = () => {}; const main = patchProcessObject(o.expandArgv1); sqlite(); Module._initPaths(); return main; }
    process.removeListener('warning', require('internal/process/warning').onWarning);
    each(changed, ({ 0: o, 1: k, 2: d }) => { if (d) ObjectDefineProperty(o, k, { __proto__: null, ...d }); else delete o[k]; });
    return full(o);
  }; }`,
https: "\ninternalBinding('util').framed(module.exports);",
// The engine reads TypeScript itself, by the file's name, and keeps what its types say: Node's stripper would take 3 MB of WebAssembly to throw that away. A source map still comes from it.
'internal/modules/typescript': `
{ const strip = module.exports.stripTypeScriptModuleTypes, { typed } = internalBinding('modules');
  module.exports.stripTypeScriptModuleTypes = (source, file) => !typed(file) || getOptionValue('--enable-source-maps') || isUnderNodeModules(file) ? strip(source, file) : source; }` };
Error.captureStackTrace = (o) => { const prep = Error.prepareStackTrace, site = new CallSite(); let s = typeof prep === 'function' ? prep(o, Array(Math.min(prep.name === 'ErrorPrepareStackTrace' ? 2 : 10, Error.stackTraceLimit)).fill(site).fill(via ?? site, 1)) : undefined; Object.defineProperty(o, 'stack', { __proto__: null, get: () => s ??= `${o.name ?? 'Error'}${o.message ? ': ' + o.message : ''}\n    at ${site}`, set: (v) => { s = v; }, configurable: true, enumerable: false }); };
{ const { get, set } = Object.getOwnPropertyDescriptor(Error.prototype, 'stack'); Object.defineProperty(Error.prototype, 'stack', { get() { if (get.call(this) === undefined || !Object.isExtensible(this)) return get.call(this); Error.captureStackTrace(this); return this.stack; }, set(value) { H.kind(this) === 'error' || typeof value !== 'string' ? Object.defineProperty(this, 'stack', { __proto__: null, value, writable: true, configurable: true, enumerable: H.kind(this) !== 'error' }) : set.call(this, value); }, configurable: true, enumerable: false }); }
for (const g of ['console', 'performance', 'print', 'require', 'load', 'loadString', 'read', 'readFile', 'readbuffer', 'printErr', 'runString']) delete globalThis[g];
const process = N.process = new (function process() {})();
N.slurp = (f, room) => { const fd = N.sys('open', f, 0, 0); if (fd < 0) return fd; const b = N.readAll(fd, room); N.sys('close', fd); return b; };
N.shared = (await import('./shared.mjs')).default(N);
for (const f of ['primordials', 'domexception', 'messageport']) compile('internal/per_context/' + f)(N.ex, P, N.privateSymbols, N.isolateSymbols);
const start = (id) => compile('internal/' + id)(process, N.require, N.binding, P);
N.env = {}; N.argv = ['node']; N.execArgv = []; N.options = { ...Object.fromEntries(Object.entries(K.options).map(([k, o]) => [k, o.value])), '--experimental-async-context-frame': true }; N.binding('process_methods').patchProcessObject(process);
compile('internal/bootstrap/realm')(process, N.binding, N.binding, P);
for (const f of ['node', 'web/exposed-wildcard', 'web/exposed-window-or-worker', 'switches/is_main_thread', 'switches/does_own_process_state']) start('bootstrap/' + f);
for (const m of ['fs', 'util', 'stream', 'os', 'internal/process/pre_execution', 'internal/modules/run_main', 'internal/process/promises']) N.require(m);
// Node's files are compiled in the image. Its TypeScript stripper with 3 MB of WebAssembly, acorn and V8's profile tools stay packed until a program asks for them.
if (!dev) for (const id of N.ids) if (!(id in compiled) && !/^(internal\/(http|quic|tls|crypto|webstreams|test_runner|debugger|inspector|sqlite|repl|worker|deps|child_process|readline|dgram|net|socket|fs\/(streams|promises|cp|rimraf|recursive_watch)|modules\/esm|source_map|async_hooks|mime|file|blob|encoding|structured_clone|perf|watch_mode|trace_events|main\/(test_runner|repl|prof|check_syntax|print_help))\/|(http|http2|tls|https|crypto|repl|sqlite|dgram|cluster|zlib|wasi|v8|worker_threads|child_process|readline|net|_tls_|_http_|async_hooks|diagnostics_channel|punycode|querystring|string_decoder|domain|trace_events|tty|vm|module|internal\/(mime|file|blob|encoding|structured_clone|async_hooks|trace_events|main\/(test_runner|repl|prof|check_syntax|print_help)))(?:\/|$))/.test(id)) compile(id);
if (!dev) for (const m of FIXED) H.module('node:' + m);
if (process.moduleLoadList.includes('NativeModule internal/worker')) throw new Error('The image holds which thread it is.');
// Everything above is the same in every run, so it is in the snapshot. A run starts here.
/** Reads the options at the head of ARGS into N.options; the words after them. Aliases and what an option turns on come from Node's own table. */
const options = (args, o = N.options, wrong) => {
  const a = [...args], bad = wrong ?? ((why) => { const b = N.enc(`${N.argv0}: ${why}\n`); N.sys('write', 2, b, b.length); N.exit(9); });
  const turn = (k, v) => { if (o[k] === v) return; if (o === N.options) N.usual.given = true; o[k] = v; if (v !== false) { for (const [x, y] of K.implies) if (x === k) turn(y, true); for (const [x, y] of K.denies) if (x === k) turn(y, false); } };
  let i = 0;
  for (; i < a.length && a[i][0] === '-' && a[i] !== '-'; i++) {
    if (a[i] === '--') { i++; break; }
    let [, k, v] = /^(--?[^=]+)(?:=(.*))?$/s.exec(a[i]); const used = new Set(), alias = (n) => K.aliases[n] && !used.has(n) && used.add(n) && K.aliases[n];
    for (let to; to = v !== undefined && alias(k + '=') || i + 1 < a.length && a[i + 1][0] !== '-' && alias(k + ' <arg>') || alias(k);) { k = to[0]; a.splice(i + 1, 0, ...to.slice(1)); }
    const type = K.options[k]?.type, off = k.startsWith('--no-') && '--' + k.slice(5);
    if (wrong && (!K.options[k] && !K.options[off] || type === K.constant('kV8Option') || WHOLE.test(k))) { bad(a[i]); continue; }
    if ([undefined, 'kNoOp', 'kV8Option', 'kBoolean'].some((t) => type === (t && K.constant(t)))) { if (off && K.options[off]) turn(off, false); else turn(k, true); continue; }
    v ??= a[++i]; if (v === undefined) { bad(`${k} requires an argument`); break; }
    const was = K.options[k].value; turn(k, Array.isArray(was) ? [...o[k], v] : typeof was === 'number' ? Number(v) : typeof was === 'object' ? { host: v.replace(/:?\d*$/, '') || was.host, port: Number(/\d*$/.exec(v)[0] || was.port) } : v);
  }
  return a.slice(i);
};
/** The words of NODE_OPTIONS: a part in double quotes is one word, with backslash escapes. */
const words = (s = '') => (s.match(/(?:"(?:\\.|[^"\\])*"|[^\s"])+/gs) ?? []).map((w) => w.replace(/"((?:\\.|[^"\\])*)"/gs, (_, q) => q.replace(/\\(.)/gs, '$1')));
/** The options a Worker cannot have, since they are of the whole process; and those among ARGS (a list, or the text of NODE_OPTIONS) with the ones that do not exist. */
const WHOLE = /^--(title|trace-event|zero-fill|security-revert|v8-pool|icu-data|openssl-|use-.*-ca$|tls-cipher|secure-heap|(force|enable)-fips|disable-(proto|wasm))/;
N.wrong = (args) => { const w = []; options(typeof args === 'string' ? words(args) : args, { ...N.options }, (x) => w.push(x)); return w.length ? w : undefined; };
/** How a program compiled ahead of time finds N.main: a global that is gone before the program runs. */
const HOOK = '__quench_main';
/** Runs the program the arguments name, or APP: the wrapped main file of a program compiled ahead of time, which gets all arguments (as in Node's single executables). */
N.main = (app) => {
  late = {};
  lateMade = {};
  N.loading = [];
  delete globalThis[HOOK];
  const list = (f) => N.dec(N.slurp('/proc/self/' + f, N.page())).split('\0').slice(0, -1), has = (f) => N.sys('access', f, C.X_OK) === 0;
  const ptrAt = (p) => Number(new DataView(N.mem(p, 8).buffer).getBigUint64(0, true));
  const selfExe = () => { if (!MAC) return N.binding('fs').readlink('/proc/self/exe'); const b = new Uint8Array(4096), sz = new Uint32Array([4096]); N.c('_NSGetExecutablePath', b, sz); return N.dec(b, 0, b.indexOf(0)); };
  N.t0 = N.now(); N.binding('performance'); N.milestones.fill(N.t0 * 1e6); N.milestones[0] = Date.now() * 1e3; const env = {};
  if (MAC) for (let p = ptrAt(N.c('_NSGetEnviron')), a; a = ptrAt(p); p += 8) { const e = N.cstr(a), i = e.indexOf('=', 1); if (i >= 0) env[e.slice(0, i)] = e.slice(i + 1); }
  else for (const e of list('environ')) { const i = e.indexOf('=', 1); env[e.slice(0, i)] = e.slice(i + 1); }
  N.env = env;
  let [me, ...args] = H.args(); if (dev || app) args.shift(); N.app = app;
  let given;
  for (let i = 0, f; !app && args[i]?.[0] === '-'; i++) if (f = /^--env-file(-if-exists)?(?:=(.*))?$/s.exec(args[i])) { const p = f[2] ?? args[++i]; try { N.binding('process_methods').loadEnvFile(p, given ??= { ...env }); } catch { const b = N.enc(`${me}: ${p}: not found${f[1] ? '. Continuing without it.' : ''}\n`); N.sys('write', 2, b, b.length); if (!f[1]) N.exit(9); } }
  N.argv0 = me; if (env.NODE_OPTIONS) options(words(env.NODE_OPTIONS)); const rest = app || args[0]?.[0] !== '-' ? args : options(args); N.execArgv = args.slice(0, args.length - rest.length); args = rest;
  // A collection comes by itself once enough was allocated.
  if (N.execArgv.some((f) => /^--expose[-_]gc$/.test(f))) Object.defineProperty(globalThis, 'gc', { __proto__: null, writable: true, configurable: true, value: function gc() { H.collect(); } });
  N.execPath = me.includes('/') ? N.require('path').resolve(me) : (env.PATH ?? '').split(':').map((d) => d + '/' + me).find(has) ?? selfExe(); N.argv = app ? [me, N.execPath, ...args] : [me, ...args];
  if (env.QUENCH_WORKER_FD) { // a Worker is a process of its own (message.mjs): Node's files for it go over those for the main thread, which are in the snapshot
    N.worker = { fd: +env.QUENCH_WORKER_FD, id: +env.QUENCH_WORKER_ID, name: env.QUENCH_WORKER_NAME }; for (const k of ['FD', 'ID', 'NAME']) delete env['QUENCH_WORKER_' + k];
    for (const f of ['is_not_main_thread', 'does_not_own_process_state']) start('bootstrap/switches/' + f);
  }
  const o = N.options, tty = MAC ? N.c('isatty', 0) === 1 : N.sys('ioctl', 0, C.TCGETS, new Uint8Array(64)) === 0;
  // v8flags (gulp, grunt) asks for V8's options and reads the lines that name one.
  const said = o['--version'] ? process.version : o['--v8-options'] && 'Options:\n' + Object.keys(K.options).filter((k) => K.options[k].type === K.constant('kV8Option')).map((k) => `  ${k}`).join('\n');
  if (said) { const b = N.enc(said + '\n'); N.sys('write', 1, b, b.length); N.exit(0); }
  N.enter(() => app ? start('main/embedding')[2]('') : start('main/' + (N.worker ? 'worker_thread' : o['--help'] ? 'print_help' : o['[has_eval_string]'] ? 'eval_string' : o['--check'] ? 'check_syntax' : o['--test'] ? 'test_runner' : args.length && args[0] !== '-' ? 'run_main_module' : tty || o['--interactive'] ? 'repl' : 'eval_stdin')));
  do { N.run(); N.enter(() => process.emit('beforeExit', process.exitCode ?? 0)); } while (alive());
  if (env.QUENCH_MISSING) { const b = N.enc([...missing].join(' ') + '\n'); N.sys('write', 2, b, b.length); }
  const { entry_point_promise_private_symbol: entry, entry_point_module_private_symbol: unit } = N.privateSymbols, main = globalThis[entry];
  if (main && H.promise(main)[0] === 'pending' && process.exitCode === undefined) { process.exitCode = 13; if (o['--warnings']) { const b = N.enc(`Warning: Detected unsettled top-level await at ${globalThis[unit]?.url ?? N.argv[1]}\n`); N.sys('write', 2, b, b.length); } }
  N.ending = true; N.enter(() => process.exit());
};
/** The image of a program compiled ahead of time keeps Node's files that its start and the modules it NAMES load; the others are packed text again, compiled when one is asked for. */
const keep = (...names) => {
  const kept = {}, walk = (id) => {
    if (kept[id] || !(id in compiled)) return;
    kept[id] = true;
    for (const [, req] of (text[id] ?? '').matchAll(/^\S.*require\('([\w/.-]+)'\)/gm)) walk(req);
  };
  ['internal/main/embedding', ...names.some((n) => n.endsWith('worker_threads')) ? ['internal/main/worker_thread'] : [], ...names.map((n) => n.replace(/^node:/, ''))].forEach(walk);
  for (const id in compiled) if (!kept[id]) delete compiled[id];
};
delete globalThis.$262;
// Nothing of the run that builds the image may stay in it. While Node's steps run here, no call reaches the system: the folder is '', which Node reads as not asked yet, and a process has no number.
// A step that asks for anything else stops the build.
{ const { options, argv, env, usual } = N, { call } = H, unknown = { getcwd: 1, getpid: 0, getppid: 0 }, wrong = [], asked = (o, f) => new Proxy(o, { get(t, k) { if (typeof k === 'string') f(k, t[k]); return t[k]; } });
  H.call = (n) => { const k = Object.keys(SYS).find((k) => SYS[k] === n); if (!(k in unknown)) wrong.push(k ?? n); return unknown[k] ?? -C.ENOSYS; };
  bootSys = (k) => { if (!(k in unknown)) wrong.push(k); return unknown[k] ?? -C.ENOSYS; };
  N.argv = ['node', 'main']; N.env = asked({}, (k) => usual.env.includes(k) || usual.env.push(k)); N.options = asked(options, (k, v) => usual.options.push([k, v])); N.binding('process_methods').patchProcessObject(process);
  usual.ahead(); Object.assign(N, { options, argv, env }); N.binding('process_methods').patchProcessObject(process); bootSys = undefined; H.call = call;
  if (wrong.length) throw new Error(`Node's start asks the system for ${wrong} while the image is built`); }
if (dev) N.main(); else { N.boot.main = N.main; N.boot.keep = keep; Object.defineProperty(globalThis, HOOK, { __proto__: null, value: N.main, configurable: true }); }
