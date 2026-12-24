// Moves inside an array keep holes, setters, frozen arrays, proxies and array-likes as the specification has them.
const show = (a) => JSON.stringify(Array.from({ length: a.length }, (_, i) => (i in a ? a[i] : "hole")));
const range = (n) => Array.from({ length: n }, (_, i) => i);
const tried = (f) => { try { return f(); } catch (e) { return e.name; } };
const holed = () => { const a = range(12); delete a[3]; delete a[7]; delete a[8]; return a; };
for (const make of [() => [], () => [1], () => range(9), () => range(40), holed]) {
  for (const move of [
    (a) => a.unshift(), (a) => a.unshift("x"), (a) => a.unshift("x", "y", "z"), (a) => a.shift(),
    (a) => a.splice(2, 0, "p", "q"), (a) => a.splice(1, 3), (a) => a.splice(1, 3, "r"), (a) => a.splice(1, 1, "s", "t", "u"),
    (a) => a.splice(0, 2, "v", "w"), (a) => a.splice(-3, 2), (a) => a.copyWithin(0, 3), (a) => a.copyWithin(3, 0), (a) => a.copyWithin(2, 1, 6),
  ]) {
    const a = make(), r = move(a);
    console.log(Array.isArray(r) && r !== a ? show(r) : r === a ? "itself" : String(r), a.length, show(a));
  }
}
const queue = range(5);
for (let i = 0; i < 100; i++) { queue.unshift(i); if (queue.length > 30) queue.pop(); }
console.log(show(queue));
const frozen = Object.freeze(range(4));
console.log(tried(() => frozen.unshift(9)), tried(() => frozen.shift()), tried(() => frozen.copyWithin(0, 1)), show(frozen));
const like = { length: 4, 0: "a", 1: "b", 3: "d" };
Array.prototype.unshift.call(like, "n"); console.log(JSON.stringify(like));
Array.prototype.shift.call(like); console.log(JSON.stringify(like));
const log = [], seen = new Proxy(range(3), { get: (t, k, r) => (log.push("get " + String(k)), Reflect.get(t, k, r)), set: (t, k, v) => (log.push("set " + String(k)), (t[k] = v), true) });
Array.prototype.unshift.call(seen, 7); console.log(log.join());
Object.defineProperty(Array.prototype, 4, { set(v) { log.push("setter " + v); }, get() { return "proto"; }, configurable: true });
const under = holed(); delete under[4]; under.unshift("u"); delete Array.prototype[4];
console.log(show(under), log[log.length - 1]);
console.log("Straße ÀÉ mixed Case 12 {|}~@[`z".toUpperCase(), "ÀÉ MiXED @[`Z".toLowerCase(), "".toUpperCase() === "", "azAZ".toUpperCase(), "azAZ".toLowerCase());
