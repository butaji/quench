// objects written as literals, read where the layout guessed from the text is right and where it is wrong
const out = [];
const sum = (o) => o.a + o.b;
const set = (o, v) => { o.a = v; return o.a; };
const make = (i) => ({ a: i, b: i + 1 });
let t = 0;
for (let i = 0; i < 300; i++) t += sum(make(i));
out.push(t);
out.push(sum({ b: 1, a: 2 }), sum({ a: 1, b: 2, c: 3 }), sum({ z: 0, a: 5, b: 6 }));
out.push(sum({ get a() { return 40; }, b: 2 }), sum({ __proto__: { a: 7 }, b: 8 }));
const grown = make(1); grown.c = 9; out.push(sum(grown), grown.c);
const cut = make(1); delete cut.a; out.push(String(sum(cut)), 'a' in cut);
const cold = Object.freeze(make(3)); set(cold, 99); out.push(cold.a);
const kept = make(4); Object.defineProperty(kept, 'a', { writable: false }); set(kept, 5); out.push(kept.a);
const said = []; const heard = { set a(v) { said.push(v); }, get a() { return 'got'; }, b: 1 };
out.push(set(heard, 6), said.join());
const seen = new Proxy(make(5), { get: (o, k) => k === 'a' ? 100 : o[k] }); out.push(sum(seen));
out.push(sum([1, 2]), sum('text'), sum(5));
try { sum(null); } catch (e) { out.push(e instanceof TypeError); }
try { set(undefined, 1); } catch (e) { out.push(e instanceof TypeError); }
class P { constructor(a, b) { this.a = a; this.b = b; } }
out.push(sum(new P(1, 2)), set(new P(1, 2), 'x'));
const many = make(0); for (let i = 0; i < 40; i++) many['k' + i] = i; out.push(sum(many), set(many, 3), many.k39);
const twice = { a: 1, b: 2, a: 3 }; out.push(sum(twice), Object.keys(twice).join());
const own = Object.create(make(8)); out.push(sum(own), set(own, 1), Object.keys(own).join());
const want = '90000 3 3 11 42 15 3 9 NaN false 3 4 got 6 106 NaN NaN NaN true true 3 x 1 3 39 5 a,b 17 1 a';
if (out.join(' ') !== want) { console.log(out.join(' ')); process.exit(1); }
console.log('js layouts ok');
