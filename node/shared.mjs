// Shared memory between the processes that workers are. It goes over Atomics before Node's own files take its functions.
export default (N) => {
  const sys = (...a) => N.sys(...a), nop = () => {};
  // A SharedArrayBuffer sent to another process: a memory file that both sides map. Each Atomics call first merges what either side wrote to any of them since the last one, under the file's lock; wait and notify are the kernel's futex, and waitAsync hears a notify over the links between the processes (N.cast in message.mjs).
  const SHARED = new WeakMap(), BY_ID = new Map(), drop = new FinalizationRegistry(({ fd, at, last, id }) => { BY_ID.delete(id); sys('munmap', at, last.length); sys('close', fd); });
  const same = (a, b, n) => !N.c('memcmp', a, b, n);
  const merge = (ab, { at, last }) => {
    const size = last.length; if (!size) return; const p = N.addr(new Uint8Array(ab)), q = N.addr(last); if (same(p, q, size) && same(at, q, size)) return;
    for (let o = 0; o < size; o += 4096) {
      const n = Math.min(4096, size - o), here = same(p + o, q + o, n); if (here && same(at + o, q + o, n)) continue;
      const mine = new Uint8Array(ab, o, n), was = last.subarray(o, o + n), now = new Uint8Array(n); N.c('memcpy', now, at + o, n);
      if (!here) { for (let i = 0; i < n; i++) if (mine[i] !== was[i]) now[i] = mine[i]; N.c('memcpy', at + o, now, n); }
      mine.set(now); was.set(now);
    }
  };
  const under = (ab, m, f) => { sys('flock', m.fd, 2); try { merge(ab, m); return f(); } finally { merge(ab, m); sys('flock', m.fd, 8); } };
  /** F on AB under its lock. What was written to the other buffers before is out by then, and what others wrote to them is here after. */
  const rest = (m) => { if (BY_ID.size > 1) for (const [id, r] of BY_ID) { const ab = r.deref(); if (ab && id !== m.id) under(ab, SHARED.get(ab), nop); } };
  const locked = (ab, m, f) => { rest(m); try { return under(ab, m, f); } finally { rest(m); } };
  const mapped = (ab, fd, id) => {
    const m = { fd, at: sys('mmap', 0, ab.byteLength, 3, 1, fd, 0), last: new Uint8Array(ab.byteLength), id: id ?? `/proc/${N.process.pid}/fd/${fd}` };
    SHARED.set(ab, m); drop.register(ab, m); BY_ID.set(m.id, new WeakRef(ab)); under(ab, m, nop); return m;
  };
  const shared = (ab) => { if (SHARED.has(ab)) return SHARED.get(ab); const fd = sys('memfd_create', 'shared', 1); sys('ftruncate', fd, ab.byteLength); return mapped(ab, fd); };
  const futex = (m, v, i, ...a) => sys('futex', m.at + v.byteOffset + i * v.BYTES_PER_ELEMENT, ...a), { wait, notify, waitAsync } = Atomics;
  const on = (k, f) => Object.defineProperty(Atomics, k, { __proto__: null, writable: true, configurable: true, value: { [k](v, ...a) { const m = SHARED.get(v?.buffer); return m ? f(m, v, ...a) : own[k](v, ...a); } }[k] }), own = { ...Object.getOwnPropertyDescriptors(Atomics) };
  for (const k in own) own[k] = own[k].value;
  for (const k of ['add', 'and', 'compareExchange', 'exchange', 'load', 'or', 'store', 'sub', 'xor']) on(k, (m, v, ...a) => locked(v.buffer, m, () => own[k](v, ...a)));
  on('notify', (m, v, i, n = Infinity) => { locked(v.buffer, m, () => notify(v, i, n)); N.cast?.(0, [m.id, v.byteOffset + i * v.BYTES_PER_ELEMENT, n]); return futex(m, v, i, 1, Math.min(n, 0x7fffffff)); });
  on('wait', (m, v, i, x, t = Infinity) => {
    if (locked(v.buffer, m, () => wait(v, i, x, 0)) === 'not-equal') return 'not-equal';
    const end = N.now() + (t >= 0 ? t : t < 0 ? 0 : Infinity);
    for (;;) {
      const left = Math.max(0, end - N.now()), r = futex(m, v, i, 0, Number(BigInt.asIntN(32, BigInt(x))), left === Infinity ? 0 : new BigInt64Array([BigInt(Math.floor(left / 1e3)), BigInt(Math.floor(left % 1e3 * 1e6))]));
      if (r !== -N.C.EINTR) { locked(v.buffer, m, nop); return r === -N.C.ETIMEDOUT ? 'timed-out' : 'ok'; }
    }
  });
  on('waitAsync', (m, v, ...a) => locked(v.buffer, m, () => waitAsync(v, ...a)));
  const woken = ([id, at, n]) => { const ab = BY_ID.get(id)?.deref(); if (ab) locked(ab, SHARED.get(ab), () => notify(new Int32Array(ab, at, 1), 0, n)); };
  return { mapped, shared, woken };
};
