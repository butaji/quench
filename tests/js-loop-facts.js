function alias(o, p, n) { let s = 0; for (let i = 0; i < n; i++) { s = s + o.b; p.b = i; } return s; }
function other(o, p, n) { let s = 0; for (let i = 0; i < n; i++) { s = s + o.b; p.c = i; } return s; }
function swap(o, p, n) { let s = 0; for (let i = 0; i < n; i++) { s = s + o.b; const t = o; o = p; p = t; } return s; }
function call(o, f, n) { let s = 0; for (let i = 0; i < n; i++) { s = s + o.b; f(o, i); } return s; }
function kinds(o, n) { let s = 0; for (let i = 0; i < n; i++) { s = s + o.b; if (i === 50) o.b = "x"; if (i === 60) o.b = 1.5; } return s; }
function shape(o, n) { let s = 0; for (let i = 0; i < n; i++) { s = s + (o.b || 0); if (i === 50) delete o.b; if (i === 70) o.b = 7; } return s; }
function nest(o, n) { let s = 0; for (let i = 0; i < n; i++) { for (let j = 0; j < 5; j++) s = s + o.b * o.a; o.a = i; } return s; }
function getter(o, n) { let s = 0; for (let i = 0; i < n; i++) s = s + o.g; return s; }
function big(o, n) { let s = 9007199254740000; for (let i = 0; i < n; i++) s = s + o.b; return s; }
function fl(o, n) { let s = 0; for (let i = 0; i < n; i++) s = s + o.f; return s; }
function chain(o, n) { let s = 0; for (let i = 0; i < n; i++) s = s + o.q.b; return s; }
function chain2(o, n) { let s = 0; for (let i = 0; i < n; i++) { s = s + o.q.b; if (i === 30) o.q = { b: 100 }; } return s; }
function two(o, p, n) { let s = 0; for (let i = 0; i < n; i++) s = s + o.b + p.b; return s; }
function neg(o, n) { let s = 0; for (let i = 0; i > -n; i--) s = s - o.b; return s; }
function whil(o) { let s = 0; while (o.b > 0) { s = s + o.b; o.b = o.b - 1; } return s; }
function lim(o) { let s = 0; for (let i = 0; i < o.n; i++) { s = s + i; if (i === 20) o.n = 40; } return s; }
let x = { a: 1, b: 2 }, y = { a: 1, b: 5 };
console.log(alias({ a: 1, b: 2 }, { a: 1, b: 3 }, 100)); console.log(alias(x, x, 100)); console.log(other(y, y, 100));
console.log(swap({ b: 1 }, { b: 10 }, 101)); console.log(swap({ b: 1 }, { z: 1, b: 10 }, 101));
console.log(call({ b: 1 }, (o, i) => { o.b = i; }, 100)); console.log(call({ b: 1 }, (o, i) => { if (i === 40) o.k = 3; }, 100));
console.log(kinds({ b: 1 }, 100)); console.log(shape({ a: 1, b: 2 }, 100)); console.log(nest({ a: 1, b: 2 }, 50));
let c = 0; console.log(getter({ get g() { return ++c; } }, 100)); console.log(big({ b: 9 }, 300)); console.log(fl({ f: 0.1 }, 100)); console.log(fl({ f: 0.5 }, 101));
console.log(chain({ q: { b: 3 } }, 100)); console.log(chain2({ q: { b: 3 } }, 100)); console.log(two({ b: 3 }, { b: 4 }, 100)); console.log(two(y, y, 10));
console.log(neg({ b: 3 }, 100)); console.log(whil({ b: 50 })); console.log(lim({ n: 30 })); console.log(big({ b: "s" }, 3)); console.log(fl({ f: undefined }, 3)); console.log(fl({ f: -0 }, 3));
console.log(alias({ a: 1, b: 2 }, new Proxy({}, { set(t, k, v) { x.b = 1000; return true; } }), 10)); console.log(getter(Object.create({ g: 4 }), 10));
