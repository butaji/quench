// Private names and symbols are kept like any other name: each class body owns its private names, and a cached place never answers for another key.
function same(got, want) { if (String(got) !== String(want)) throw new Error("got " + got + ", want " + want); }
function kind(f) { try { return f(); } catch (e) { return e.constructor.name; } }
const make = () => class A {
  #x = 1; #y; static #s = 5;
  get #g() { return this.#x + 1; } set #g(v) { this.#x = v; } get #o() { return 7; } #m() { return this.#x * 10; }
  constructor(y) { this.#y = y; this.z = 3; this[Symbol.toStringTag] = "T"; }
  turn() { this.#g = this.#g + 1; this.#x++; return [this.#x, this.#y, this.#g, this.#m(), this.#o].join(); }
  static next() { return A.#s++; }
  static read(o) { return o.#x; } static write(o, v) { o.#x = v; return o.#x; } static has(o) { return #x in o; }
  static method(o) { o.#m = 1; } static getter(o) { o.#o = 1; }
};
const A = make(), B = make(), a = new A(1), b = new B(2);
same(a.turn(), "4,1,5,40,7"); same(a.turn(), "7,1,8,70,7"); same(b.turn(), "4,2,5,40,7");
for (let i = 0; i < 4; i++) {
  same(kind(() => A.read(a)), 7); same(kind(() => A.read(b)), "TypeError"); same(kind(() => B.read(a)), "TypeError"); same(kind(() => B.read(b)), 4);
  same(kind(() => A.write(b, 1)), "TypeError"); same(A.write(a, 7), 7);
  same(kind(() => A.method(a)), "TypeError"); same(kind(() => A.getter(a)), "TypeError"); same(kind(() => A.read(1)), "TypeError");
}
same([A.has(a), A.has(b), A.next(), A.next(), B.next(), a, JSON.stringify(a)], 'true,false,5,6,5,[object T],{"z":3}');
same(Reflect.ownKeys(a).map(String), "z,Symbol(Symbol.toStringTag)");

const q = Symbol("q"), o = { b: 1, [q]: 2, a: 3, 5: 4 };
o.c = 1; delete o.b; o.b = 8;
same(Reflect.ownKeys(o).map(String), "5,a,c,b,Symbol(q)"); same(o[q], 2);

// One place reads a getter, a plain field and a table in turn.
const g = { get v() { return this.k; }, k: 1 }, h = { __proto__: g, k: 2 }, d = { v: 4 };
delete d.v; d.v = 5;
const read = (x) => x.v;
same([g, h, d, g, d, h, { v: 9 }, g].map(read), "1,2,5,1,5,2,9,1");
Object.defineProperty(g, "v", { get() { return "n"; }, configurable: true });
same([g, h, d, g].map(read), "n,n,5,n");

// A field defines, whatever the object already holds, and a sealed object takes none.
class Given { constructor(o) { return o; } }
class Field extends Given { f = 1; #p = 2; static p(o) { return o.#p; } }
for (let i = 0; i < 3; i++) {
  const x = new Field({ get f() { return 9; } }); same([x.f, Field.p(x)], "1,2");
  same(new Field({}).f, 1); same(kind(() => new Field(Object.freeze({}))), "TypeError"); same(kind(() => new Field(x)), "TypeError");
}
const f = function foo(a, b) {};
same([f.length, f.name, delete f.name, f.name, (() => {}).name], "2,foo,true,,");
console.log("js keys ok");
