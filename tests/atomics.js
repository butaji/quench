// The Atomics object: whole numbers of every kind, what was there before comes back, and what is no place for it.
const tried = f => { try { return String(f()); } catch (e) { return e.name; } };
for (const T of [Int8Array, Uint8Array, Int16Array, Uint16Array, Int32Array, Uint32Array, BigInt64Array]) {
  const a = new T(3), n = x => T === BigInt64Array ? BigInt(x) : x, r = [];
  r.push(Atomics.store(a, 1, n(200)), Atomics.add(a, 1, n(100)), Atomics.sub(a, 1, n(7)), Atomics.or(a, 1, n(64)), Atomics.and(a, 1, n(-9)), Atomics.xor(a, 1, n(3)));
  r.push(Atomics.exchange(a, 1, n(-1)), Atomics.compareExchange(a, 1, n(-1), n(5)), Atomics.compareExchange(a, 1, n(6), n(9)), Atomics.load(a, 1), Atomics.notify(new Int32Array(1), 0, 1));
  console.log(T.name, r.join(' '));
}
console.log(tried(() => Atomics.load(new Int8Array(2), 2)), tried(() => Atomics.load([1], 0)), tried(() => Atomics.add(new Float64Array(2), 0, 1)), Atomics.isLockFree(4), Atomics.isLockFree(3));
console.log(typeof Atomics, Object.keys(Atomics).length >= 0);
