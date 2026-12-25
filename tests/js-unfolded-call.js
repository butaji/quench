// A function called by its plain name is unfolded where it is known: replaced functions, recursion, closures, classes and missing functions stay right.
let out = [];
function add(a, b) { return a + b; }
var twice = (x) => add(x, x);
function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }
function counter(k) { let c = 0; function up() { c += k; return c; } return { up, get: () => up() + up(), run(n) { let s = 0; for (let i = 0; i < n; i++) s += up(); return s; } }; }
function self() { return this === undefined ? "none" : typeof this; }
function strict() { "use strict"; return this === undefined; }
function many(a, b, c, d, e) { return [a, b, c, d, e, arguments.length].join(""); }
function run(n, f) { let s = 0; for (let i = 0; i < n; i++) s += add(i, 1) + twice(i) + f(i, 2); return s; }
for (let k = 0; k < 60; k++) run(400, k % 7 ? add : Math.max);
out.push(run(400, add), run(400, Math.max), run(400, (a, b) => a * b), fib(20));
const c = counter(2), d = counter(5); for (let k = 0; k < 60; k++) { c.run(100); d.run(100); } out.push(c.run(3), d.run(3), c.get(), d.get());
add = function (a, b) { return a - b; }; out.push(run(400, add)); twice = null;
try { run(4, Math.min); } catch (e) { out.push(e.constructor.name); }
class K { } function calls(f) { try { return f(); } catch (e) { return e.constructor.name; } }
for (let k = 0; k < 3000; k++) calls(k % 2 ? K : self); out.push(calls(K), calls(self), calls(strict), calls(5));
function five(x) { return many(x, 1, 2, 3, 4) + many(x) + many(); } for (let k = 0; k < 3000; k++) five(k); out.push(five(9));
function odd(n) { return n === 0 ? false : even(n - 1); } function even(n) { return n === 0 ? true : odd(n - 1); } for (let k = 0; k < 2000; k++) even(k & 31); out.push(even(100), odd(100));
const text = out.join(" ");
console.log(text === "320400 319603 399400 6765 36012 90030 24018 60045 158400 TypeError TypeError object true TypeError 912345910 true false" ? "js unfolded call ok" : text);
