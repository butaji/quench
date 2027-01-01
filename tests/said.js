// What both languages can say: printed as JavaScript and as Lua it does the same (qc/quench/say.qc).
function fib(n) { if (n < 2) { return n; } return fib(n - 1) + fib(n - 2); }
function even(n) { if (n === 0) return true; return odd(n - 1); }
function odd(n) { if (n === 0) return false; return even(n - 1); }
function gcd(a, b) { while (b !== 0) { let t = a % b; a = b; b = t; } return a; }
function make(k) { return function (x) { return (x + k) * 2; }; }
function late() { return later; }
function steps(n) {
  let s = 0; let i = 0;
  while (true) { if (i >= n) { break; } else if (i % 2 === 0) { s += i; } i = i + 1; }
  return s;
}
let o = { x: 1, y: 2, f: make(1) }; let z; var later = 7;
z = o.x; z += 5; o.y -= 3 * z;
console.log(fib(20)); console.log(gcd(48, 36)); console.log(make(3)(4)); console.log(steps(10)); console.log(even(10)); console.log(late());
console.log("say \"hi\"\n\\"); console.log(0 - o.y); console.log(-(2 + 1)); console.log(!(1 < 2)); console.log(1 < 2 && 3 > 2 || false);
console.log(7 - (3 - 1)); console.log((1 + 2) * 3); console.log(1 | 2 ^ 3); console.log(o.f(z)); console.log((1 | 6) === 7); console.log(o["x"]); console.log(1.5);
if (z > 3) console.log("more"); else console.log("less");
let text = ""; let k = 0;
while (k < 3) { text += k + ","; k += 1; }
console.log(text + "end"); console.log("a" + 1.5 + -2);
for (let d = 3; d > 0; --d) { let part = ""; for (let j = 0; j < d; j++) part += j; console.log(part); }
