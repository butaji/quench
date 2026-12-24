// Keep the script closed so direct calls can use the numeric compiler.
if (id("before") !== "before" || third("a", "b", "c") !== "c") throw "hoisted fallback";
function id(x) { return x; }
function sum(a, b) { return a + b; }
function third(a, b, c) { return c; }
function zero() { return -0; }
function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }

function left(n) { return n === 0 ? -17 : right(n - 1); }
function right(n) { return n === 0 ? 23 : left(n - 1); }
function relay(n) { return n === 0 ? 3 : fraction(n - 1); }
function fraction(n) { return n === 0 ? 0.25 : relay(n - 1); }
if (left(5) !== 23 || right(5) !== -17 || left(6) !== -17) throw "integer exits";
if (relay(5) !== 0.25 || fraction(5) !== 3 || relay(6) !== 3) throw "fractional exit";
if (fib(20) !== 6765 || fib("10") !== 55 || fib(2.5) !== 2) throw "recursive call";
if (id(1.25) + id(0.75) !== 2 || id(1e100) / id(1e100) !== 1) throw "float call";
if (id("a") + id(3) !== "a3" || id(1) + id("b") !== "1b") throw "concatenation";
if (sum("3", 2) + id(1) !== "321" || third(2, 3, "x") + 1 !== "x1") throw "fallback";
if (id() !== undefined || id("extra", 0) !== "extra" || third(1, 2) !== undefined) throw "entry arity";
if (sum(1, "2") !== "12" || sum("a", "b") !== "ab") throw "mixed addition";
if (id(2n) + id(3n) !== 5n) throw "bigint";
if (1 / zero() !== -1 / 0 || 1 / (id(-0) * id(2)) !== -1 / 0) throw "signed zero";
if (id(0 / 0) === id(0 / 0)) throw "nan";
if (1 / id(0) !== Infinity || 1 / id(-0) !== -Infinity) throw "zero sign at numeric boundary";
if (id(Infinity) !== Infinity || id(-Infinity) !== -Infinity) throw "infinite numeric result";
if (id(140737488355327) !== 140737488355327 || id(140737488355328) !== 140737488355328 ||
    id(-140737488355328) !== -140737488355328 || id(-140737488355329) !== -140737488355329) throw "48-bit boundary";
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
let visits = 0;
let boxed = { valueOf() { visits++; return "8"; } };
if (id(boxed - 1) !== 7 || id(16 / boxed) !== 2 || id(boxed * 3) !== 24 || visits !== 3)
  throw "numeric argument conversion";
if (!Object.is(id(0 * -1), -0) || id(1 / -0) !== -Infinity) throw "literal zero sign";
if (id(3n - 1n) !== 2n || id("s" + 1) !== "s1") throw "non-number arguments";
let mixedError = false;
try { id({ valueOf() { visits++; return 2n; } } - 1); }
catch (e) { mixedError = e instanceof TypeError; }
if (!mixedError || visits !== 4) throw "mixed numeric domains";
console.log("numeric calls ok");
