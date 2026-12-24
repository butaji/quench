// Keep the script closed so direct calls can use the numeric compiler.
function id(x) { return x; }
function sum(a, b) { return a + b; }
function third(a, b, c) { return c; }
function zero() { return -0; }
function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }

if (fib(20) !== 6765 || fib("10") !== 55 || fib(2.5) !== 2) throw "recursive call";
if (id(1.25) + id(0.75) !== 2 || id(1e100) / id(1e100) !== 1) throw "float call";
if (id("a") + id(3) !== "a3" || id(1) + id("b") !== "1b") throw "concatenation";
if (sum("3", 2) + id(1) !== "321" || third(2, 3, "x") + 1 !== "x1") throw "fallback";
if (id(2n) + id(3n) !== 5n) throw "bigint";
if (1 / zero() !== -1 / 0 || 1 / (id(-0) * id(2)) !== -1 / 0) throw "signed zero";
if (id(0 / 0) === id(0 / 0)) throw "nan";
let n = 0;
if (id(n++) + id(n++) !== 1 || n !== 2) throw "argument evaluation";
let v = 1.0;
for (let i = 0; i < 4; i++) v = 0.5 * (v + 2 / v);
if (Math.floor(v * 1000) !== 1414) throw "float recurrence";
let z = 1.0;
for (let i = 0; i < 3; i++) z *= -0.0;
if (1 / z !== -1 / 0) throw "loop signed zero";
let mixed = 1.0;
for (let i = 0; i < 2; i++) mixed += "!";
if (mixed !== "1!!") throw "non-numeric loop";
console.log("numeric calls ok");
