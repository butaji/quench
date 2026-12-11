// OPS_PER_ITER=1000000
// Primitive (S3, type change mid-run): weight sees small integers in the first loop of each run and non-integer
// doubles in the second, so the argument and the accumulator change kind mid-run. The edge fact recorded for the
// integer phase misses in the double phase and the unit re-specializes on the joined kind.
function weight(v, k) { return v * k + 1; }
function runIter() {
  var acc = 0;
  for (var j = 0; j < 500000; j++) acc = acc + weight(j, 3);
  for (var j = 0; j < 500000; j++) acc = acc + weight(j + 0.5, 3);
  return acc | 0;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p68_kind_flip " + sum);
