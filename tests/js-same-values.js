let q = [2, , 1];
console.log(q.length, typeof q[1], 1 in q, q.map(x => typeof x).join());
let r = [null];
console.log(r[0] === null, JSON.parse('null') === null, String(null), JSON.stringify(r), [null].map(x => x === null).join());
console.log(Object.getPrototypeOf(Object.prototype) === null);
try { z; let z = 1; } catch (e) { console.log(e.name); }
function h() { return w; }
try { h(); } catch (e) { console.log(e.name); }
let w = 1;
console.log([1,,2].indexOf(undefined), Object.keys([1,,2]).join());
