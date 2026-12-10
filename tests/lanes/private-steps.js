// Private names defined, marked, checked and stored in lane activations, with their errors.
class Base { constructor(o) { return o; } }
class Stamp extends Base {
  #v = 1;
  static has(o) { return #v in o; }
  static bump(o) { o.#v++; return o.#v; }
}
class Counter {
  #n = 0; #m() { return this.#n; } get #g() { return this.#n * 2; } set #s(v) { this.#n = v; }
  static #st = 5; static st() { return Counter.#st++; }
  step(k) { this.#n += k; return this.#m() + this.#g; }
  put(v) { this.#s = v; return this.#n; }
  static peek(o) { return o.#n; }
  static store(o, v) { o.#n = v; }
  static callM(o) { o.#m = 1; }
}
function attempt(f) { try { return String(f()); } catch (e) { return e.constructor.name; } }
const out = [];
let total = 0;
for (let i = 0; i < 2000; i++) { const c = new Counter(); total += c.step(i) + c.put(i & 7); }
out.push(total, Counter.st(), Counter.st());
const plain = {};
new Stamp(plain);
out.push(Stamp.has(plain), Stamp.has({}), Stamp.bump(plain));
out.push(attempt(() => new Stamp(plain)));
out.push(attempt(() => new Stamp(Object.preventExtensions({}))));
out.push(attempt(() => Counter.peek({})));
out.push(attempt(() => Counter.store({}, 1)));
out.push(attempt(() => Counter.callM(new Counter())));
const frozen = new Counter(); Object.freeze(frozen); Counter.store(frozen, 9);
out.push(Counter.peek(frozen));
for (let i = 0; i < 1000; i++) Counter.store(frozen, i);
out.push(Counter.peek(frozen), attempt(() => Stamp.bump({})));
console.log(out.join('\n'));
