// forms: Specialized
// IteratorClose looks `return` up through a Proxy iterator's `get` trap.
const log = []; const it = new Proxy({ next() { return { done: false, value: 1 }; } }, { get(t, k) { log.push(String(k)); return t[k]; } }); const [a] = { [Symbol.iterator]() { return it; } }; print(log.join());
// expect: next,return
