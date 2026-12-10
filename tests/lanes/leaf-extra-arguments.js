// Leaves called with more values than parameters: arrows and strict functions drop the extras,
// a function reading `arguments` still sees them, and a leaf's getter-driven activation keeps
// working.
const noop = () => {};
function strictPair(a) { "use strict"; return a + 1; }
function sloppyOne(a) { return a; }
const holder = { get value() { return 7; } };
const readsGetter = (o) => o.value;
let sum = 0;
for (let n = 0; n < 5000; n++) {
  noop("debug", n, { n }, [n]);
  sum += strictPair(n, n, n) + sloppyOne(1, 2, 3) + readsGetter(holder, 1, 2, 3);
}
let lengths = [];
for (let n = 0; n < 3; n++) lengths.push((function (a) { return arguments.length; })(1, 2, 3));
console.log(sum, lengths.join(","), noop.length, strictPair(1, 2), typeof noop(1, 2, 3, 4, 5));
