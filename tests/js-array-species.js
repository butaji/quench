// Arrays made by concat, slice, map, filter, splice and flat ask for their maker. Every way to change the answer is seen at once.
const out = [], show = a => (a.constructor && a.constructor.name) + ":" + a.length + ":" + Array.from(a).join();
const all = a => out.push([a.concat([7, 8]), a.slice(1, 3), a.map(x => x + 1), a.filter(x => x > 1), a.slice().splice(0, 1), a.flat()].map(show).join(" "));
for (let i = 0; i < 300; i++) { [1, 2, 3].concat([4]); [1, 2, 3].slice(1); }
all([1, 2, 3]);
class Sub extends Array {} all(Sub.from([1, 2, 3])); class Plain extends Array { static get [Symbol.species]() { return Array; } } all(Plain.from([1, 2, 3]));
const own = [1, 2, 3]; own.constructor = { [Symbol.species]: Sub }; all(own); own.constructor = undefined; all(own); own.constructor = { [Symbol.species]: null }; all(own);
own.constructor = 5; try { own.slice(); } catch (e) { out.push(e.name); } own.constructor = { [Symbol.species]: 5 }; try { own.concat(1); } catch (e) { out.push(e.name); }
const spread = { length: 2, 0: "a", 1: "b", [Symbol.isConcatSpreadable]: true }; out.push(show([1].concat(spread, { length: 1, 0: "c" }).slice(0, 3)));
const shut = [4, 5]; shut[Symbol.isConcatSpreadable] = false; out.push([1].concat(shut).length, [1].concat([4, 5]).length);
Array.prototype[Symbol.isConcatSpreadable] = false; out.push([1].concat([4, 5]).length); delete Array.prototype[Symbol.isConcatSpreadable]; out.push([1].concat([4, 5]).length);
Object.prototype[Symbol.isConcatSpreadable] = true; out.push([1].concat({ length: 3 }).length); delete Object.prototype[Symbol.isConcatSpreadable]; out.push([1].concat({ length: 3 }).length);
const C = Array.prototype.constructor; Array.prototype.constructor = Sub; all([1, 2, 3]); Array.prototype.constructor = C; all([1, 2, 3]);
const d = Object.getOwnPropertyDescriptor(Array, Symbol.species); Object.defineProperty(Array, Symbol.species, { get() { return Sub; }, configurable: true }); all([1, 2, 3]);
Object.defineProperty(Array, Symbol.species, { value: undefined, configurable: true }); all([1, 2, 3]); delete Array[Symbol.species]; all([1, 2, 3]); Object.defineProperty(Array, Symbol.species, d); all([1, 2, 3]);
const truth = x => { let n = 0; for (let i = 0; i < 3; i++) if (x) n++; return n + (!x ? 10 : 0) + (x && 1 ? 100 : 0) + (x ? 1000 : 0); };
for (let i = 0; i < 20000; i++) { truth(out); truth(i & 1); }
out.push([{}, [], () => 1, null, undefined, 0, -0, 0.5, NaN, "", "0", 0n, 5n, Symbol(), true, false, new Boolean(false), new Proxy({}, {})].map(truth).join());
console.log(out.join("\n"));
