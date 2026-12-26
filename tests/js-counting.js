// script: its top functions are the global object's.
// Functions that take numbers, give a number and call only each other run as raw workers; nothing outside may tell.
function check(ok, what) { if (!ok) throw new Error("counting functions: " + what); }
function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }
check(fib(15) === 610 && fib(2.5) === 2 && fib(-1.5) === -1.5, "numbers: " + fib(2.5));
check(fib("1") === "1" && fib("3") === 2, "strings: " + fib("3"));
check(fib(true) === true && fib(null) === null && typeof fib({ valueOf() { return 1; } }) === "object", "other values");
check(fib.length === 1 && fib.name === "fib" && String(fib).startsWith("function fib(n)"), "as a value");
check(typeof new fib(5) === "object" && fib.call(null, 10) === 55 && [5, 6].map(fib).join() === "5,8", "other calls");
function grow(n, x) { return n === 0 ? x : grow(n - 1, x * 16); }
check(grow(20, 1) === 2 ** 80 && grow(12, 1) === 2 ** 48 && grow(400, 1) === Infinity, "past the whole numbers");
function minus(n) { return n === 0 ? -0 : minus(n - 1) * 1; }
check(Object.is(minus(3), -0) && Object.is(minus(0), -0), "minus zero");
function whole(n) { return n <= 0.5 ? 1.5 : whole(n - 1) + 0.5; }
check(Object.is(whole(1), 2) && ["a", "b", "c"][whole(1)] === "c" && String(whole(1)) === "2", "whole again");
function big(n) { return n < 2 ? n : big(n - 1) + big(n - 2); }
let mixed = ""; try { big(5n); } catch (e) { mixed = e.name; }
check(mixed === "TypeError", "bigint: " + mixed);
function even(n) { return n === 0 ? 1 : odd(n - 1); }
function odd(n) { return n === 0 ? 0 : even(n - 1); }
check(even(10) === 1 && even(7) === 0 && odd(7) === 1, "each other");
const keptOdd = odd;
globalThis.odd = function (n) { return "new " + n; };
check(even(10) === "new 9" && keptOdd(3) === "new 1", "one rewritten: " + keptOdd(3));
globalThis.odd = keptOdd;
check(even(10) === 1, "and back");
function outer(k) {
  function first(n) { return n === 0 ? k0 : first(n - 1); }
  function second(n) { return n < 1 ? 7 : second(n - 1); }
  const k0 = k;
  return [first, second];
}
check(outer(3)[0](4) === 3 && outer(3)[1](4) === 7, "in a function");
globalThis.fib = outer(1)[1];
check(fib(5) === 7, "a local one in place of a global one");
function lone(n) { return n < 1 ? 7 : lone(n - 1) + 1; }
const wasLone = lone;
globalThis.lone = outer(1)[1];
check(wasLone(3) === 8 && lone(3) === 7, "same number, other function: " + wasLone(3));
const half = (n) => n < 1 ? n : half(n / 2);
const steps = function (n) { return n < 1 ? 0 : hop(n) + 1; }, hop = (n) => { return steps(n - 1); };
check(half(8) === 0.5 && half("0.25") === "0.25", "const arrow");
check(steps(5) === 5 && hop(5) === 4 && half.name === "half" && steps.length === 1, "const functions");
let made = ""; try { new half(3); } catch (e) { made = e.name; }
check(made === "TypeError" && typeof new steps(2) === "object" && !("prototype" in half), "an arrow makes nothing: " + made);
let early = ""; try { later(2); } catch (e) { early = e.name; }
const later = (n) => n < 1 ? 1 : later(n - 1) * n;
check(early === "ReferenceError" && later(5) === 120 && later(25) === 1.5511210043330986e25, "before its const: " + early);
let put = ""; try { (0, eval)("later = 1"); } catch (e) { put = e.name; }
check(put === "TypeError" && later(3) === 6, "a const stays: " + put);
let loose = (n) => n < 1 ? 1 : loose(n - 1); const wasLoose = loose; loose = () => 5;
check(wasLoose(2) === 5, "a let does not");
function deep(n) { return n === 0 ? 0 : deep(n - 1) + 1; }
let fell = ""; try { deep(1e9); } catch (e) { fell = e.name; }
check(fell === "RangeError" && deep(100) === 100, "stack: " + fell);
function eased(n, d) { const h = d * 0.5; if (n < 1) return h; return eased(n - 1, h + 1) + h; }
check(eased(5, 3) === 6.984375 && eased("5", 3) === 6.984375 && Object.is(eased(0, 4), 2), "a float held in between");
console.log("counting functions ok");
