// The callee getter runs before its argument, even after the loop folds.
let x = 1.0;
for (let i = 0; i < 200000; i++) x = 0.5 * (x + 2.0 / x);
const floor = Math.floor;
let reads = 0;
Object.defineProperty(Math, "floor", {
  configurable: true,
  get() {
    ++reads;
    x = reads === 1 ? "2.75" : 2;
    return floor;
  }
});
const scaled = Math.floor(1000.0 * x);
if (scaled !== 2750 || reads !== 1) throw new Error("stale numeric slot");
const divided = Math.floor(11.0 / x);
if (divided !== 5 || reads !== 2) throw new Error("stale divisor");
console.log(scaled, divided, reads);
