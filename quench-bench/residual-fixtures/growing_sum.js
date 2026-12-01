// A sum that grows by a loop's counter (`s += i`), reached again around an outer loop whose test joins two
// conditions: the analysis settles (its ranges widen a bit a round), and the sum's int32 bound holds.
function work(n) {
  let s = 0;
  for (let i = 0; i < n; i++) s += i;
  return s;
}
const n = +process.argv[process.argv.length - 1];
let e = 0;
let t = 0;
for (let k = 0; e < 1 || k < n; k++) {
  t += work(1000);
  e = e + 0.5;
}
let ok = 0;
if (e >= 1 && t === 499500 * n) ok = 1;
console.log("growing_sum", ok);
