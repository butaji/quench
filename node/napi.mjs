// Node-API: native addons call the C functions below. K.napi gives their names and parameters, read from Node's headers; here is only what each one does.
// A shared object written at the first dlopen exports the names. Each jumps into the engine with its arguments copied to A; its status goes back the same way.
const CODE = 'SbsREREREREREUmJA0mJewhJiXMQSYlTGEmJSyBNiUMoTYlLMPJBDxFDYEiNdCQISY17OLkFAAAA80ilU1VBVEFVQVZBV0iD7AhIvyIiIiIiIiIiMfZIuDMzMzMzMzMz/9BIg8QIQV9BXkFdQVxdW0m7ERERERERERFJiwPDSIn4SIn3SInWSInKTInBTYnISIPsCP/QSIPECEjB4BBIwfgQw1NIiftIi3sQSItzGP9TCEiJ3zH2W2oDWIN/BAB1F1ZXUIs/SInmahhaagFYDwVIg8QYMcDDahBYwzHA69tqAVjr1moCWOvRSItHCEiJBjHAw0iLfyAx9und////';
// Where CODE's parts begin: enter copies the arguments and keeps the six registers that are C's (the frame's address stands at 2 and 114, the closure at 76, the engine's entry at 88); call(f, ...args) keeps f's result in 48 bits;
// work(w) runs an async work on its thread; the last four are the functions any thread may call: they write {kind, handle, data} to the pipe of the main thread; uv_async_send does it for the function whose address its handle keeps.
const PARTS = { quench_call: 126, quench_work: 163, napi_call_threadsafe_function: 220, napi_acquire_threadsafe_function: 224, napi_release_threadsafe_function: 229, napi_get_threadsafe_function_context: 234, uv_async_send: 244 }, MUTEX = ['init', 'destroy', 'lock', 'unlock'];
MUTEX.forEach((n, i) => { PARTS['uv_mutex_' + n] = 255 + 14 * i; }); // libuv's mutex is pthread's: xor esi, esi; mov rax, pthread's; jmp rax
/** The shared object with the functions NAMES: number i enters the engine with i in rax. */
const library = (names, code) => {
  const all = [...names, ...Object.keys(PARTS)], syms = 288, strs = syms + 24 * (all.length + 1), text = '\0' + all.join('\0') + '\0', hash = strs + text.length + 7 & ~7, at = hash + 16 + 4 * all.length + 15 & ~15, stubs = at + code.length, dyn = stubs + 10 * names.length + 4095 & ~4095;
  const b = new Uint8Array(dyn + 96), v = new DataView(b.buffer), u32 = (p, ...xs) => xs.forEach((x, i) => v.setUint32(p + 4 * i, x, true)), u64 = (p, ...xs) => xs.forEach((x, i) => u32(p + 8 * i, x, 0));
  b.set([127, 69, 76, 70, 2, 1, 1]); u32(16, 0x3e0003, 1); u64(24, 0, 64, 0); u32(48, 0, 0x380040, 4, 0);
  [[1, 5, 0, dyn], [1, 6, dyn, 96], [2, 6, dyn, 96], [0x6474e551, 6, 0, 0]].forEach(([type, flags, from, size], i) => { u32(64 + 56 * i, type, flags); u64(72 + 56 * i, from, from, from, size, size, type === 1 ? 4096 : 8); });
  for (let i = 0; i < text.length; i++) b[strs + i] = text.charCodeAt(i);
  b.set(code, at); u32(hash, 1, all.length + 1, 1);
  let name = 1; all.forEach((n, i) => { const s = syms + 24 * (i + 1), to = i < names.length ? stubs + 10 * i : at + PARTS[n]; u32(s, name, 0x10012); u64(s + 8, to, 1); name += n.length + 1; u32(hash + 12 + 4 * i, i + 1); });
  names.forEach((_, i) => { const p = stubs + 10 * i; b[p] = 0xb8; u32(p + 1, i); b[p + 5] = 0xe9; u32(p + 6, at - p - 10); });
  u32(hash + 8 + 4 * all.length, all.length); u64(dyn, 4, hash, 5, strs, 6, syms, 10, text.length, 11, 24, 0, 0);
  return b;
};
/** Loads a shared object whose functions named as FNS's run those: the arguments come in the frame A, the number a function returns goes back. */
export const natives = (N, A, fns, flags = 0) => {
  const run = Object.values(fns), code = new Uint8Array(255 + 14 * MUTEX.length), v = new DataView(code.buffer), far = (o, x) => v.setBigUint64(o, BigInt(x), true);
  code.set(Uint8Array.fromBase64(CODE)); MUTEX.forEach((n, i) => { code.set([0x31, 0xf6, 0x48, 0xb8], 255 + 14 * i); far(259 + 14 * i, N.c('dlsym', 0, `pthread_mutex_${n}\0`)); code.set([0xff, 0xe0], 267 + 14 * i); });
  const [apply, at, held] = N.H.entry(() => { const r = run[A[0]](); A[0] = r; A[1] = Math.floor(r / 2 ** 32); }); far(2, N.addr(A)); far(114, N.addr(A)); far(76, at); far(88, apply); (N.stubs ??= []).push(held, A);
  const so = library(Object.keys(fns), code), fd = N.sys('memfd_create', 'natives', 1); N.sys('write', fd, so, so.length);
  const lib = N.c('dlopen', `/proc/self/fd/${fd}`, N.C.RTLD_NOW | flags); if (!lib) throw new Error(N.cstr(N.c('dlerror'))); N.sys('close', fd); return lib;
};
const build = (N) => {
  const { H, K } = N, { C, c, addr } = N, { Buffer } = N.require('buffer');
  class Status { constructor(n) { this.n = n; } }
  const bad = (n) => { throw new Status(n); }, must = (ok, n = 1) => { if (!ok) bad(n); }, isObject = (v) => (typeof v === 'object' && v !== null) || typeof v === 'function', object = (v) => { must(isObject(v), 2); return v; }, func = (v) => { must(typeof v === 'function', 1); return v; };
  // Memory: words as numbers, bytes copied in and out.
  const eight = new Uint8Array(8), word = new DataView(eight.buffer), low = (n) => word.setUint32(0, n, true), whole = (lo, hi) => (hi | 0) * 2 ** 32 + lo;
  const PUT = { bool: [1, (x) => low(+x)], int32: [4, low], int64: [8, (x) => { low(x); word.setUint32(4, Math.floor(x / 2 ** 32), true); }], big: [8, (x) => word.setBigInt64(0, x, true)], double: [8, (x) => word.setFloat64(0, x, true)] };
  const put = (p, type, x) => { if (p) { PUT[type][1](x); c('memcpy', p, eight, PUT[type][0]); } };
  const bytes = (p, n) => { const b = Buffer.alloc(n); if (n) c('memcpy', b, p, n); return b; }, halves = (p, n) => { const b = new Uint32Array(2 * n); if (n) c('memcpy', b, p, 8 * n); return b; }, words = (p, n, b = halves(p, n)) => Array.from({ length: n }, (_, i) => whole(b[2 * i], b[2 * i + 1]));
  const text = (p, n = -1, enc = 'utf8') => { must((p || !n) && n >= -1 && n < 2 ** 31); if (!p) return ''; if (enc !== 'utf16le') return bytes(p, n < 0 ? c('strlen', p) : n).toString(enc); if (n < 0) for (n = 0; bytes(p + 2 * n, 2).readUInt16LE(); n++); return bytes(p, 2 * n).toString(enc); };
  const kept = [], keep = (b) => { kept.push(b); return addr(b); }, room = (...xs) => { const p = c('malloc', 8 * xs.length); xs.forEach((x, i) => put(p + 8 * i, 'int64', x)); return p; };
  // Values: a handle is an index of V; a scope is the length V had, and what a closed one held goes when the next handle is made: addons return such a handle. T holds what C names by a number: references, promises, works.
  const V = [undefined], T = new Map(), envs = [undefined], settle = () => { if (shut) { V.length = shut; shut = 0; } }, hand = (v) => { settle(); return V.push(v) - 1; }; let last = 0, shut = 0, now;
  const id = (o) => { T.set(++last, o); return last; }, of = (n) => T.get(n) ?? bad(1);
  /** Calls the C function F of the addon ENV in a scope of its own, with a handle for each [value] among the arguments; throws what it left pending. */
  const native = (env, f, ...a) => call(env, f, env.id, ...a), call = (env, f, ...a) => {
    settle(); const n = V.length, was = now; let r; env.last = 0; now = env;
    try { r = V[c('quench_call', f, ...a.map((x) => Array.isArray(x) ? hand(x[0]) : x)) >>> 0]; } finally { V.length = n; shut = 0; now = was; }
    if (env.pending) { const [e] = env.pending; env.pending = undefined; throw e; }
    return r;
  };
  const callable = (env, name, cb, data) => { must(cb); const f = function (...args) { return native(env, cb, [{ this: this, args, data, target: new.target }]); }; Object.defineProperty(f, 'name', { value: name, configurable: true }); return f; };
  const gone = new FinalizationRegistry((f) => N.later(f)), wraps = new WeakMap(), externals = N.externals = new WeakMap(), tags = new WeakMap();
  // Made apart from the object it ends: a closure keeps all of its maker's scope.
  const ending = (env, cb, data, hint) => { const run = () => { if (env.ends.delete(run)) native(env, cb, data, hint); }; env.ends.add(run); return run; };
  /** Runs the C finalizer CB(data, hint) when O is gone, or at the exit; gives what stops that. */
  const finalize = (env, o, cb, data, hint) => { if (!cb) return nop; const run = ending(env, cb, data, hint); gone.register(o, run, run); return () => { env.ends.delete(run); gone.unregister(run); }; };
  const nop = () => {}, refer = (v, count) => { const weak = isObject(v) || (typeof v === 'symbol' && Symbol.keyFor(v) === undefined) ? new WeakRef(v) : undefined; return id({ count, weak, v: count || !weak ? v : undefined }); };
  const fields = (env, o, p, n, stat) => {
    must(p || !n); const half = halves(p, 8 * n), all = words(p, 8 * n, half); // what follows a 32-bit field is not set
    for (let i = 0; i < 8 * n; i += 8) {
      const [text8, key, method, getter, setter, value, , data] = all.slice(i, i + 8), at = half[2 * i + 12], name = text8 ? text(text8) : V[key], label = typeof name === 'symbol' ? `[${name.description}]` : name; must(typeof name === 'symbol' || typeof name === 'string', 4);
      const d = { enumerable: !!(at & C.napi_enumerable), configurable: !!(at & C.napi_configurable) }, writable = !!(at & C.napi_writable);
      Reflect.defineProperty(stat && !(at & C.napi_static) ? o.prototype : o, name, getter || setter ? { ...d, get: getter ? callable(env, label, getter, data) : undefined, set: setter ? callable(env, label, setter, data) : undefined } : { ...d, writable, value: method ? callable(env, label, method, data) : V[value] }) || bad(1);
    }
  };
  const wrapped = (v, drop) => { const w = wraps.get(object(v)); must(w); if (drop) { wraps.delete(v); w.stop(); } return w.data; };
  const error = (Type, code, msg) => { must(typeof msg === 'string', 3); const e = new Type(msg); if (code !== undefined) { must(typeof code === 'string', 3); e.code = code; } return e; };
  const thrown = (env, Type, code, msg) => { env.pending = [error(Type, code ? text(code) : undefined, msg ? text(msg) : '')]; };
  const write = (enc, unit) => (env, v, buf, size, result) => {
    must(typeof v === 'string', 3); const b = Buffer.from(v, enc); if (!buf) { must(result); return b.length / unit; } if (!size) return 0;
    let n = Math.min(b.length, (size - 1) * unit); if (enc === 'utf8' && n < b.length) while (n && (b[n] & 0xc0) === 0x80) n--;
    c('memcpy', buf, Buffer.concat([b.subarray(0, n), Buffer.alloc(unit)]), n + unit); return n / unit;
  };
  const number = (v) => { must(typeof v === 'number', 6); return v; }, bigint = (v) => { must(typeof v === 'bigint', 17); return v; }, kind = (v) => H.kind(v), buffer = (v, n = 19) => { must(kind(v) === 'arraybuffer', n); return v; };
  const view = (v, ...outs) => { const { length, data, buffer: b, offset } = outs[0]; put(length, 'int64', v.length ?? v.byteLength); put(data, 'int64', v.byteLength ? addr(v) : 0); put(b, 'int64', hand(v.buffer)); put(offset, 'int64', v.byteOffset); };
  const fresh = (b, data) => { put(data, 'int64', b.byteLength ? addr(new Uint8Array(b.buffer ?? b, b.byteOffset ?? 0, b.byteLength)) : 0); return b; };
  /** Memory an addon hands over: a copy of it, and the addon's own bytes end with the copy. */
  const lend = (env, b, cb, data, hint) => { finalize(env, b, cb, data, hint); return b; };
  const VIEWS = [Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float32Array, Float64Array, BigInt64Array, BigUint64Array, globalThis.Float16Array];
  const TYPES = { undefined: 0, boolean: 2, number: 3, string: 4, symbol: 5, object: 6, function: 7, bigint: 9 }, raise = (Type, code, msg) => { throw Object.assign(new Type(msg), { code }); };
  const names = (o, own, filter, texts) => {
    const all = [], seen = new Set(), skip = (d) => (filter & 1 && !d.writable && !d.get) || (filter & 2 && !d.enumerable) || (filter & 4 && !d.configurable);
    for (let p = o; p; p = own ? null : Object.getPrototypeOf(p)) for (const k of Reflect.ownKeys(p)) { if (seen.has(k)) continue; seen.add(k); const d = Reflect.getOwnPropertyDescriptor(p, k); if (!d || skip(d) || filter & (typeof k === 'symbol' ? 16 : 8)) continue; all.push(!texts && typeof k === 'string' && /^(0|[1-9]\d{0,9})$/.test(k) ? +k : k); }
    return all;
  };
  const invoke = (recv, f, argc, argv) => { must(argv || !argc); return Reflect.apply(func(f), recv, words(argv, argc).map((h) => V[h])); };
  // Work of other threads: they write to one pipe, which the event loop watches while a function or a work holds it open.
  const pipe = new Int32Array(2), handle = { live: 0, get refed() { return this.live > 0; } }; let running = 0; const waiting = [];
  const hold = (t, on) => { if (t.held !== on) { t.held = on; handle.live += on ? 1 : -1; } };
  const start = () => { while (running < 4 && waiting.length) { const w = waiting.shift(), t = new BigUint64Array(1); running++; w.state = 'runs'; const r = c('pthread_create', t, 0, c('dlsym', 0, 'quench_work\0'), w.at); must(!r, 9); c('pthread_detach', Number(t[0])); } };
  const ended = (w, status) => { hold(w, false); w.state = 'done'; w.complete?.(status); }, queue = (w) => { T.set(w.at, w); w.state = 'waits'; hold(w, true); waiting.push(w); start(); };
  const release = (t, abort) => { if (t.closing) return; if (!abort && --t.threads > 0) return; t.closing = true; put(t.at + 4, 'int32', 1); N.later(() => { hold(t, false); if (t.finalizer) native(t.env, t.finalizer, t.finalData, t.context); }); };
  const got = ([what, at, data]) => {
    const t = T.get(at); if (!t) return;
    if (what === 3) { running--; start(); ended(t, 0); } else if (what === 1) t.threads++; else if (what === 2) release(t, data % 2 ** 32 === 1);
    else if (!t.closing || !t.f) { if (t.js) native(t.env, t.js, t.f ? [t.f] : 0, t.context, data); else t.f(); }
  };
  const listen = () => { if (pipe[0]) return; N.sys('pipe2', pipe, C.O_CLOEXEC); N.sys('fcntl', pipe[1], 1031, 1 << 20); N.watch(pipe[0], C.POLLIN, () => { const b = new BigInt64Array(1536), n = N.sys('read', pipe[0], b, b.byteLength) / 8; for (let i = 0; i < n; i += 3) { const m = Array.from(b.subarray(i, i + 3), Number); N.later(() => got(m)); } }, handle); };
  const same = (type, big) => (env, v, result, lossless) => { const x = big(64, bigint(v)); put(lossless, 'bool', x === v); return BigInt.asIntN(64, x); };
  const sized = (enc) => (env, p, n) => text(p, n, enc), lent = (enc) => (env, p, n, cb, hint, result, copied) => { const s = text(p, n, enc); put(copied, 'bool', true); if (cb) native(env, cb, p, hint); return s; };
  const has = (o, k) => k in Object(object(o)), get = (env, o, k) => { must(o != null, 2); return o[k]; }, set = (env, o, k, v) => { Reflect.set(object(o), k, v); };
  const key = (k) => { must(typeof k === 'string' || typeof k === 'symbol', 4); return k; };
  /** What each function does: its arguments after the environment, values already looked up; what it gives goes to its result pointer. A thrown Status is its status, any other error stays pending. */
  const F = {
    get_undefined: () => undefined, get_null: () => null, get_global: () => globalThis, get_boolean: (env, v) => !!(v & 255), create_object: () => ({}), create_array: () => [], create_array_with_length: (env, n) => new Array(n < 0 || n >= 2 ** 31 ? 0 : n),
    create_double: (env, v) => v, create_int32: (env, v) => v, create_uint32: (env, v) => v >>> 0, create_int64: (env, v) => v,
    create_string_latin1: sized('latin1'), create_string_utf8: sized('utf8'), create_string_utf16: sized('utf16le'), create_property_key_latin1: sized('latin1'), create_property_key_utf8: sized('utf8'), create_property_key_utf16: sized('utf16le'),
    create_external_string_latin1: lent('latin1'), create_external_string_utf16: lent('utf16le'),
    create_symbol: (env, d) => { must(d === undefined || typeof d === 'string', 3); return Symbol(d); }, symbol_for: (env, p, n) => Symbol.for(text(p, n)), create_function: (env, name, n, cb, data) => callable(env, name ? text(name, n) : '', cb, data),
    create_error: (env, code, msg) => error(Error, code, msg), create_type_error: (env, code, msg) => error(TypeError, code, msg), create_range_error: (env, code, msg) => error(RangeError, code, msg), create_syntax_error: (env, code, msg) => error(SyntaxError, code, msg),
    typeof: (env, v) => v === null ? 1 : typeof v === 'object' && externals.has(v) ? 8 : TYPES[typeof v],
    get_value_double: (env, v) => number(v), get_value_int32: (env, v) => number(v) | 0, get_value_uint32: (env, v) => number(v) >>> 0, get_value_bool: (env, v) => { must(typeof v === 'boolean', 7); return v; },
    get_value_int64: (env, v) => { number(v); return Number.isFinite(v) ? BigInt(Math.trunc(Math.min(Math.max(v, -(2 ** 63)), 2 ** 63))) - (v >= 2 ** 63 ? 1n : 0n) : 0n; },
    get_value_string_latin1: write('latin1', 1), get_value_string_utf8: write('utf8', 1), get_value_string_utf16: write('utf16le', 2),
    coerce_to_bool: (env, v) => !!v, coerce_to_number: (env, v) => Number(typeof v === 'bigint' ? raise(TypeError, undefined, 'Cannot convert a BigInt value to a number') : v), coerce_to_object: (env, v) => { must(v != null, 2); return Object(v); }, coerce_to_string: (env, v) => `${v}`,
    get_prototype: (env, o) => Object.getPrototypeOf(object(o)), get_property_names: (env, o) => names(object(o), false, 18, true), get_all_property_names: (env, o, mode, filter, conv) => names(object(o), mode === 1, filter, conv === 1),
    set_property: set, has_property: (env, o, k) => has(o, k), get_property: get, delete_property: (env, o, k) => Reflect.deleteProperty(object(o), k), has_own_property: (env, o, k) => Object.hasOwn(object(o), key(k)),
    set_named_property: (env, o, p, v) => set(env, o, text(p), v), has_named_property: (env, o, p) => has(o, text(p)), get_named_property: (env, o, p) => get(env, o, text(p)),
    set_element: (env, o, i, v) => set(env, o, i >>> 0, v), has_element: (env, o, i) => has(o, i >>> 0), get_element: (env, o, i) => get(env, o, i >>> 0), delete_element: (env, o, i) => Reflect.deleteProperty(object(o), i >>> 0),
    define_properties: (env, o, n, p) => fields(env, object(o), p, n), is_array: (env, v) => Array.isArray(v), get_array_length: (env, v) => { must(Array.isArray(v), 8); return v.length; }, strict_equals: (env, a, b) => a === b,
    call_function: (env, recv, f, argc, argv) => invoke(recv, f, argc, argv), make_callback: (env, ctx, recv, f, argc, argv) => invoke(object(recv), f, argc, argv), new_instance: (env, f, argc, argv) => { must(argv || !argc); return Reflect.construct(func(f), words(argv, argc).map((h) => V[h])); },
    instanceof: (env, o, f) => { if (typeof f !== 'function') raise(TypeError, 'ERR_NAPI_CONS_FUNCTION', 'Constructor must be a function'); return o instanceof f; },
    get_cb_info: (env, info, argc, argv, self, data) => { const i = V[info]; if (argv) { must(argc); const [n] = words(argc, 1); const b = new Uint32Array(2 * n); for (let j = 0; j < n; j++) b[2 * j] = hand(i.args[j]); if (n) c('memcpy', argv, b, 8 * n); } put(argc, 'int64', i.args.length); if (self) put(self, 'int64', hand(i.this)); put(data, 'int64', i.data); },
    get_new_target: (env, info, result) => { const t = V[info].target; put(result, 'int64', t ? hand(t) : 0); }, define_class: (env, name, n, cb, data, count, props) => { must(name); const f = callable(env, text(name, n), cb, data); fields(env, f, props, count, true); return f; },
    wrap: (env, o, data, cb, hint, result) => { object(o); must(!wraps.has(o)); wraps.set(o, { data, stop: finalize(env, o, cb, data, hint) }); return result ? refer(o, 0) : 0; }, unwrap: (env, o) => wrapped(o), remove_wrap: (env, o) => wrapped(o, true),
    create_external: (env, data, cb, hint) => { const o = Object.create(null); externals.set(o, data); finalize(env, o, cb, data, hint); return o; }, get_value_external: (env, v) => { must(isObject(v) && externals.has(v)); return externals.get(v); },
    add_finalizer: (env, o, data, cb, hint, result) => { object(o); must(cb); finalize(env, o, cb, data, hint); return result ? refer(o, 0) : 0; }, post_finalizer: (env, cb, data, hint) => { N.later(() => native(env, cb, data, hint)); },
    create_reference: (env, v, n) => { must(env.version >= 10 || isObject(v) || typeof v === 'symbol', 1); return refer(v, n >>> 0); }, delete_reference: (env, r) => { of(r); T.delete(r); }, reference_ref: (env, r) => { const t = of(r); if (!t.count) t.v = t.weak ? t.weak.deref() : t.v; return ++t.count; },
    reference_unref: (env, r) => { const t = of(r); must(t.count, 9); if (!--t.count && t.weak) t.v = undefined; return t.count; }, get_reference_value: (env, r, result) => { const t = of(r), v = t.count || !t.weak ? t.v : t.weak.deref(); put(result, 'int64', v === undefined ? 0 : hand(v)); },
    open_handle_scope: () => hand(), close_handle_scope: (env, s) => { shut = s; }, open_escapable_handle_scope: () => hand(), close_escapable_handle_scope: (env, s) => { shut = s + 1; T.delete(-s); }, escape_handle: (env, s, h, result) => { must(!T.has(-s), 12); T.set(-s, 1); V[s] = h; put(result, 'int64', s); },
    throw: (env, e) => { env.pending = [e]; }, throw_error: (env, code, msg) => thrown(env, Error, code, msg), throw_type_error: (env, code, msg) => thrown(env, TypeError, code, msg), throw_range_error: (env, code, msg) => thrown(env, RangeError, code, msg), throw_syntax_error: (env, code, msg) => thrown(env, SyntaxError, code, msg),
    is_error: (env, v) => kind(v) === 'error', is_exception_pending: (env) => !!env.pending, get_and_clear_last_exception: (env) => { const e = env.pending; env.pending = undefined; return e?.[0]; },
    get_last_error_info: (env, result) => { env.error ??= keep(new Uint8Array(24)); put(env.error, 'int64', env.last ? messages[env.last] ??= keep(N.enc(K.napiMessages[env.last] + '\0')) : 0); put(env.error + 20, 'int32', env.last); put(result, 'int64', env.error); return Status; },
    is_arraybuffer: (env, v) => kind(v) === 'arraybuffer', create_arraybuffer: (env, n, data) => fresh(new ArrayBuffer(n), data), create_external_arraybuffer: (env, data, n, cb, hint) => lend(env, new Uint8Array(bytes(data, n)).buffer, cb, data, hint), create_external_buffer: (env, n, data, cb, hint) => lend(env, bytes(data, n), cb, data, hint), create_external_sharedarraybuffer: () => bad(22),
    get_arraybuffer_info: (env, b, data, length) => { must(/arraybuffer$/.test(kind(b))); fresh(b, data); put(length, 'int64', b.byteLength); }, is_sharedarraybuffer: (env, v) => kind(v) === 'sharedarraybuffer', create_sharedarraybuffer: (env, n, data) => fresh(new SharedArrayBuffer(n), data),
    is_typedarray: (env, v) => ArrayBuffer.isView(v) && kind(v) !== 'dataview', is_dataview: (env, v) => kind(v) === 'dataview',
    create_typedarray: (env, type, n, b, at) => { must(/arraybuffer$/.test(kind(b))); const A = VIEWS[type] ?? bad(1), size = A.BYTES_PER_ELEMENT; if (at % size) raise(RangeError, 'ERR_NAPI_INVALID_TYPEDARRAY_ALIGNMENT', `start offset of ${A.name} should be a multiple of ${size}`); if (n * size + at > b.byteLength) raise(RangeError, 'ERR_NAPI_INVALID_TYPEDARRAY_LENGTH', 'Invalid typed array length'); return new A(b, at, n); },
    get_typedarray_info: (env, v, type, length, data, b, offset) => { must(ArrayBuffer.isView(v) && kind(v) !== 'dataview'); put(type, 'int32', VIEWS.findIndex((A) => A?.name === v[Symbol.toStringTag])); view(v, { length, data, buffer: b, offset }); },
    create_dataview: (env, n, b, at) => { must(/arraybuffer$/.test(kind(b))); if (n + at > b.byteLength) raise(RangeError, 'ERR_NAPI_INVALID_DATAVIEW_ARGS', 'byte_offset + byte_length should be less than or equal to the size in bytes of the array passed in'); return new DataView(b, at, n); }, get_dataview_info: (env, v, length, data, b, offset) => { must(kind(v) === 'dataview'); view(v, { length, data, buffer: b, offset }); },
    create_buffer: (env, n, data) => fresh(Buffer.alloc(n), data), create_buffer_copy: (env, n, from, data) => fresh(bytes(from, n), data), create_buffer_from_arraybuffer: (env, b, at, n) => { buffer(b); if (at + n > b.byteLength) raise(RangeError, 'ERR_OUT_OF_RANGE', 'The byte offset + length is out of range'); return Buffer.from(b, at, n); },
    is_buffer: (env, v) => ArrayBuffer.isView(v), get_buffer_info: (env, v, data, length) => { must(ArrayBuffer.isView(v)); fresh(v, data); put(length, 'int64', v.byteLength); }, detach_arraybuffer: (env, b) => { object(b); buffer(b).transfer(); }, is_detached_arraybuffer: (env, b) => kind(b) === 'arraybuffer' && b.detached,
    get_version: () => +K.versions.napi, get_node_version: () => version ??= room(...((v) => [v[0] + v[1] * 2 ** 32, v[2], keep(N.enc('node\0'))])(K.versions.node.split('.').map(Number))),
    create_promise: (env, deferred) => { const p = Promise.withResolvers(); put(deferred, 'int64', id(p)); return p.promise; }, resolve_deferred: (env, d, v) => { of(d).resolve(v); T.delete(d); }, reject_deferred: (env, d, v) => { of(d).reject(v); T.delete(d); }, is_promise: (env, v) => kind(v) === 'promise',
    run_script: (env, s) => { must(typeof s === 'string', 3); return (0, eval)(s); }, adjust_external_memory: (env, n) => outside += n, create_date: (env, t) => new Date(t), is_date: (env, v) => kind(v) === 'date', get_date_value: (env, v) => { must(kind(v) === 'date', 18); return Date.prototype.getTime.call(v); },
    create_bigint_int64: (env, v, result) => BigInt.asIntN(64, exact()), create_bigint_uint64: () => BigInt.asUintN(64, exact()), get_value_bigint_int64: same('int64', BigInt.asIntN), get_value_bigint_uint64: same('uint64', BigInt.asUintN),
    create_bigint_words: (env, sign, n, p) => { must(n >= 0 && n < 2 ** 31); if (n > 2 ** 24) raise(RangeError, undefined, 'Maximum BigInt size exceeded'); const b = new BigUint64Array(n); if (n) c('memcpy', b, p, 8 * n); const v = b.reduceRight((a, w) => a << 64n | w, 0n); return sign ? -v : v; },
    get_value_bigint_words: (env, v, sign, count, to) => { bigint(v); must(count); const all = []; for (let x = v < 0n ? -v : v; x; x >>= 64n) all.push(BigInt.asUintN(64, x)); if (to) { const n = Math.min(words(count, 1)[0], all.length); if (n) c('memcpy', to, BigUint64Array.from(all), 8 * n); put(sign, 'int32', +(v < 0n)); } put(count, 'int64', all.length); },
    set_instance_data: (env, data, cb, hint) => { env.data = data; env.ends.delete(env.end); if (cb) env.ends.add(env.end = () => native(env, cb, data, hint)); }, get_instance_data: (env, to) => { must(to); put(to, 'int64', env.data ?? 0); },
    type_tag_object: (env, o, p) => { object(o); must(!tags.has(o)); tags.set(o, bytes(p, 16).toString('hex')); }, check_object_type_tag: (env, o, p) => tags.get(object(o)) === bytes(p, 16).toString('hex'), object_freeze: (env, o) => { Object.freeze(object(o)); }, object_seal: (env, o) => { Object.seal(object(o)); },
    async_init: () => 1, async_destroy: nop, open_callback_scope: () => 1, close_callback_scope: nop, get_uv_event_loop: (env) => env.id, fatal_exception: (env, e) => { N.fatal(e, false); }, get_module_file_name: (env) => env.file ??= keep(N.enc(N.require('internal/url').pathToFileURL(env.path).href + '\0')),
    add_env_cleanup_hook: (env, f, arg) => { must(f); hooks.push([f, arg]); }, remove_env_cleanup_hook: (env, f, arg) => { const i = hooks.findIndex((h) => h[0] === f && h[1] === arg); if (i >= 0) hooks.splice(i, 1); }, add_async_cleanup_hook: (env, f, arg, result) => { must(f); const h = [f, arg], n = id(h); h.async = n; hooks.push(h); put(result, 'int64', n); },
    create_async_work: (env, resource, name, execute, complete, data) => { must(execute); listen(); const at = room(pipe[1], execute, env.id, data), w = { at, complete: complete && ((status) => native(env, complete, status, data)) }; T.set(at, w); return at; }, queue_async_work: (env, at) => queue(of(at)),
    delete_async_work: (env, at) => { of(at); T.delete(at); c('free', at); }, cancel_async_work: (env, at) => { const w = of(at), i = waiting.indexOf(w); must(i >= 0, 9); waiting.splice(i, 1); N.later(() => ended(w, 11)); },
    create_threadsafe_function: (env, f, resource, name, max, threads, finalData, finalizer, context, js) => { must(threads > 0); if (f === undefined) must(js); else func(f); listen(); const at = room(pipe[1], context), t = { env, at, f, threads, finalData, finalizer, context, js }; T.set(at, t); hold(t, true); return at; },
    ref_threadsafe_function: (env, at) => hold(of(at), true), unref_threadsafe_function: (env, at) => hold(of(at), false),
  };
  let version, outside = 0, registered, foreign; const messages = [], hooks = [];
  // The frame: word 0 is the function's number, then its integer arguments, the first floating one at 12; the status goes to word 0.
  const A = new Uint32Array(32), exact = () => BigInt(A[5]) << 32n | BigInt(A[4]), int = (i) => whole(A[2 * i], A[2 * i + 1]), float = new Float64Array(A.buffer);
  const RUNS = /^(call_f|make_|new_|run_|(get|set|has|delete)_(own_|named_)?(property|element)|get_all|has_own|define_|coerce|instanceof|wrap|resolve_|reject_|create_(typed|datav|bigint_w|date|promise|buffer_from))/;
  const LOOSE = /wrap$|finalizer|call_function|make_callback|value_string|delete_|reference_/, OUT = { 'napi_value*': [(v) => hand(v), 'int64'], 'bool*': [(v) => v, 'bool'], 'double*': [(v) => v, 'double'], 'int32_t*': [(v) => v, 'int32'], 'uint32_t*': [(v) => v, 'int32'], 'napi_valuetype*': [(v) => v, 'int32'] };
  /** One function as the engine enters it: reads the arguments by their types, runs, writes the result. */
  const entry = ([name, params]) => {
    const short = name.replace(/^(node_api|napi)_/, ''), f = F[short], runs = RUNS.test(short), at = params.findIndex(([, n]) => /^(result|promise|is_\w+|adjusted_value|remove_handle|version|loop)$/.test(n)), out = OUT[params[at]?.[0]] ?? [(v) => v, 'int64'];
    let ints = 1; const read = params.slice(1).map(([type, n]) => { if (type === 'double') return () => float[12]; const i = ++ints; return type === 'napi_value' ? /^(code|description|async_\w+|func|resource_object)$/.test(n) && short !== 'call_function' ? () => V[int(i)] : () => { const h = int(i); must(h > 0 && h < V.length); return V[h]; } : /^(size_t|int64_t)$|\*$|^(napi|node_api)_(ref|deferred|\w*scope|async\w*|callback\w*|\w*finalize|\w*hook\w*|threadsafe\w*)$/.test(type) ? () => int(i) : () => A[2 * i] | 0; });
    return () => {
      const env = envs[int(1)]; if (!env) return 1; if (runs && env.pending) return env.last = 10;
      try {
        const args = read.map((r) => r()), to = at < 0 ? 0 : args[at - 1]; if (at >= 0) must(to || LOOSE.test(short));
        const r = f(env, ...args); if (r === Status) return 0; if (to && (r !== undefined || out[1] === 'int64' && params[at][0] === 'napi_value*' && !/^(get_reference_value|escape_handle|get_new_target)$/.test(short))) put(to, typeof r === 'bigint' && params[at][0] !== 'napi_value*' ? 'big' : out[1], out[0](r));
        return env.last = env.pending && runs ? 10 : 0;
      } catch (e) { if (e instanceof Status) return env.last = e.n; env.pending = [e]; return env.last = 10; }
    };
  };
  const bare = { napi_module_register: () => { registered = int(1); return 0; }, node_module_register: () => { foreign = true; return 0; }, napi_remove_async_cleanup_hook: () => { const n = int(1), i = hooks.findIndex((h) => h.async === n); if (i >= 0) hooks.splice(i, 1); T.delete(n); return 0; }, napi_fatal_error: () => { const [p, n, q, m] = [1, 2, 3, 4].map(int), s = `FATAL ERROR: ${p ? text(p, n) : ''} ${q ? text(q, m) : ''}\n`; N.sys('write', 2, s, H.size(s)); N.process.abort(); } };
  // libuv, as far as addons call it beside Node-API: a loop is its addon's number; U holds what we keep for a handle.
  const U = new Map(), alive = (t, on) => hold(t, (t.active = on) && !t.weak), stop = (t) => { if (t.fd !== undefined) N.watch(t.fd, 0); alive(t, false); return 0; }, ref = (weak) => () => { const t = U.get(int(1)); if (t) { t.weak = weak; alive(t, t.active); } return 0; };
  const POLL = [[1, 1], [2, 4], [4, 0x2000], [8, 2]], polled = (from, to, x) => POLL.reduce((r, p) => x & p[from] ? r | p[to] : r, 0), born = (loop, h, t) => { listen(); U.set(h, t); put(h + 8, 'int64', loop); return 0; };
  const uv = {
    uv_default_loop: () => (now ?? envs.at(-1)).id, uv_strerror: () => messages[A[2] | 0] ??= keep(N.enc((N.uv[A[2] | 0]?.[1] ?? `Unknown system error ${A[2] | 0}`) + '\0')), uv_ref: ref(false), uv_unref: ref(true),
    uv_async_init: () => { const [loop, h, f] = [1, 2, 3].map(int), env = envs[loop]; listen(); const at = room(pipe[1], 0), t = { env, at, held: false, f: () => call(env, f, h) }; T.set(at, t); born(loop, h, t); put(h + 32, 'int64', at); alive(t, true); return 0; },
    uv_poll_init: () => { const loop = int(1); return born(loop, int(2), { env: envs[loop], fd: A[6] | 0, held: false, get refed() { return this.held; } }); }, uv_poll_stop: () => stop(U.get(int(1))),
    uv_poll_start: () => { const h = int(1), events = polled(0, 1, A[4]), f = int(3), t = U.get(h); N.watch(t.fd, events, (r) => call(t.env, f, h, 0, polled(1, 0, r & (C.POLLERR | C.POLLHUP) ? r | events : r)), t); alive(t, true); return 0; },
    uv_close: () => { const h = int(1), f = int(2), t = U.get(h); stop(t); U.delete(h); T.delete(t.at); if (t.at) put(t.at + 4, 'int32', 1); N.later(() => { if (f) call(t.env, f, h); }); return 0; },
    uv_queue_work: () => { const [loop, req, work, done] = [1, 2, 3, 4].map(int); listen(); const at = room(pipe[1], work, req, 0); queue({ at, complete: (status) => { T.delete(at); c('free', at); if (done) call(envs[loop], done, req, status && -C.ECANCELED); } }); return 0; },
  };
  let loaded; const load = () => {
    if (loaded) return; text(c('strerror', 0)); N.at('dlerror'); // both are looked up now: a lookup clears the error that dlerror tells
    const list = Object.entries(K.napi).filter(([n]) => !PARTS[n] && !bare[n]);
    natives(N, A, { ...Object.fromEntries(list.map((l) => [l[0], entry(l)])), ...bare, ...uv }, C.RTLD_GLOBAL); loaded = true;
  };
  const refused = () => Object.assign(new Error(text(c('dlerror'))), { code: 'ERR_DLOPEN_FAILED' }), inits = new Map();
  N.unload = () => { while (hooks.length) { const [f, arg] = hooks.at(-1), h = hooks.pop(); if (h.async) c('quench_call', f, h.async, arg); else c('quench_call', f, arg); } for (const env of envs) for (const f of [...env?.ends ?? []].reverse()) f(); };
  N.flush = () => c('fflush', 0);
  return {
    dlopen(module, path, flags = C.RTLD_LAZY) {
      if (arguments.length < 2) throw Object.assign(new Error('process.dlopen needs at least 2 arguments.'), { code: 'ERR_MISSING_ARGS' });
      load(); registered = 0; foreign = false; const file = N.enc(path + '\0'), so = c('dlopen', addr(file), flags & ~C.RTLD_LAZY | C.RTLD_NOW), sym = (n) => c('dlsym', so, n), any = path.replace(/\.abi\d+\./, '.napi.'); if (!so && any !== path && N.require('fs').existsSync(any)) return this.dlopen(module, any, flags); if (!so) throw refused(); // built for V8: the package's build for every engine lies beside it
      if (foreign || sym('node_register_module_v' + K.versions.modules)) throw Object.assign(new Error(`${path}: the addon is built against V8, not Node-API`), { code: 'ERR_DLOPEN_FAILED' });
      const init = sym('napi_register_module_v1') || (registered ? words(registered + 16, 1)[0] : inits.get(so)); if (!init) throw Object.assign(new Error(registered ? 'Module has no declared entry point.' : `Module did not self-register: '${file && path}'.`), { code: 'ERR_DLOPEN_FAILED' }); inits.set(so, init);
      const ask = sym('node_api_module_get_api_version_v1'), env = { id: envs.length, path, ends: new Set(), last: 0, version: ask ? c('quench_call', ask) : 8 }; envs.push(env);
      const given = module.exports, r = native(env, init, [given]); if (r !== undefined && r !== given) module.exports = r;
    },
  };
};
export default { process_methods: (N) => { let made; return { dlopen(...a) { return (made ??= build(N)).dlopen(...a); } }; } };
