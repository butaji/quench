// Shared memory between the processes that workers are. It goes over Atomics before Node's own files take its functions.
export default (N) => {
  const sys = (...a) => N.sys(...a), nop = () => {};
  // A SharedArrayBuffer sent to another process: a memory file that both sides map. Each Atomics call on it first merges what either side wrote since the last one, under the file's lock; wait and notify are the kernel's futex, and waitAsync hears a notify over the links between the processes (N.cast in message.mjs).
  const SHARED = new WeakMap(), BY_ID = new Map(), drop = new FinalizationRegistry(({ fd, at, last, id }) => { BY_ID.delete(id); sys('munmap', at, last.length); sys('close', fd); });
  const merge = (ab, { fd, last }) => {
    const mine = new Uint8Array(ab), now = new Uint8Array(last.length); let wrote = false; sys('pread64', fd, now, now.length, 0);
    for (let i = 0; i < now.length; i++) { if (mine[i] !== last[i]) { now[i] = mine[i]; wrote = true; } else mine[i] = now[i]; last[i] = now[i]; }
    if (wrote) sys('pwrite64', fd, now, now.length, 0);
  };
  const locked = (ab, m, f) => { sys('flock', m.fd, 2); try { merge(ab, m); return f(); } finally { merge(ab, m); sys('flock', m.fd, 8); } };
  const mapped = (ab, fd, id) => {
    const m = { fd, at: sys('mmap', 0, ab.byteLength, 3, 1, fd, 0), last: new Uint8Array(ab.byteLength), id: id ?? `/proc/${N.process.pid}/fd/${fd}` };
    SHARED.set(ab, m); drop.register(ab, m); BY_ID.set(m.id, new WeakRef(ab)); locked(ab, m, nop); return m;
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
