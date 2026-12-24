// A closure made in a loop keeps its own round's variables, also when its body is long enough to be read again only when it is called.
function one(set) { const r = {}; for (const type of set) r[type] = function () { if (r === 1) throw new Error("the type does not allow so many arguments"); return type; }; return r; }
function two(set) { const r = {}; for (const type of set) { const x = type; r[type] = () => { if (r === 1) throw new Error("the type does not allow so many arguments"); return x; }; } return r; }
function three(set) { const r = {}; for (const type of set) (function () { r[type] = function () { if (r === 1) throw new Error("the type does not allow so many arguments"); return type; }; })(); return r; }
function four(set) { const r = {}; for (let i = 0; i < set.length; i++) r[set[i]] = () => { if (r === 1) throw new Error("the type does not allow so many arguments"); return set[i]; }; return r; }
function five(set) { const r = {}; for (const type in { a: 1, b: 2 }) switch (type) { default: let y = type; r[type] = () => { if (r === 1) throw new Error("the type does not allow so many arguments"); return y; }; } return r; }
function six(set) { const r = {}; for (const type of set) try { throw type; } catch (e) { let z = e; { r[type] = class { static at() { if (r === 1) throw new Error("the type does not allow so many arguments"); return z + e; } }.at; } } return r; }
function seven(set) { return function () { const r = {}; for (const type of set) r[type] = function () { if (r === 1) throw new Error("the type does not allow so many arguments"); return type; }; return r; }(); }
for (const make of [one, two, three, four, five, seven]) {
  const r = make(["a", "b"]);
  if (r.a() !== "a" || r.b() !== "b") throw new Error(make.name + ": " + r.a() + r.b());
}
const r = six(["a", "b"]);
if (r.a() !== "aa" || r.b() !== "bb") throw new Error("six: " + r.a() + r.b());
console.log("ok");
