// A hot function runs its light code first and its full code later: both give the same answers, and the function,
// its properties and the variables it holds stay the same object throughout.
// script
function counter(start) { let n = start; return function step(by) { n += by; return n; }; }
function fib(n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }
class Box { constructor(v) { this.v = v; } add(o) { return new Box(this.v + o.v); } }
const mix = (a, b) => (a ^ (b << 3)) + (a & 7) / 2;
const one = counter(0), two = counter(1000);
one.tag = 'one';
const until = Date.now() + 700;
let rounds = 0, wrong = 0;
while (Date.now() < until) {
  let sum = 0, box = new Box(0);
  const before = one(0), other = two(0);
  for (let i = 0; i < 3000; i++) { one(1); two(-1); sum += mix(i, i + 1); box = box.add(new Box(i)); }
  if (one(0) - before !== 3000 || two(0) - other !== -3000) wrong++;
  if (box.v !== 4498500 || sum !== 36202086) wrong++;
  if (fib(15) !== 610 || one.tag !== 'one' || one.name !== 'step') wrong++;
  rounds++;
}
if (wrong || rounds < 3) throw new Error(wrong + " wrong in " + rounds + " rounds");
