// A hot function is parsed again from its own text: what it means still comes from where it stands.
function same(got, want) { if (got !== want) throw new Error("got " + got + ", want " + want); }
class Base { #n = 2; size() { return 1; } static peek(o) { return o.#n; } add(k) { return this.#n + k; } }
class Child extends Base { size() { return super.size() + 1; } get twice() { return this.size() * 2; } static of() { return new Child(); } }
const plain = { __proto__: { base() { return 10; } }, sum(a) { return super.base() + a; }, async later(a) { return a + 1; } };
function strictThis() { "use strict"; const f = function () { return this === undefined ? 1 : 0; }; return f; }
function sloppyThis() { return this === globalThis ? 1 : 0; }
function Made() { const seen = () => new.target === Made ? 1 : 0; this.seen = seen; }
const strict = strictThis(), made = new Made(), child = Child.of();
const text = (a, b = a + 1) => ({ v: `${a}-${b}` }).v; // the text ends at the expression
let n = 0;
for (let i = 0; i < 45000; i++) n += child.size() + child.twice + child.add(1) + Base.peek(child) + plain.sum(1) + strict() + sloppyThis() + made.seen() + text(1).length;
same(n, 45000 * (2 + 4 + 3 + 2 + 11 + 1 + 1 + 1 + 3));
console.log("js hot context ok");
