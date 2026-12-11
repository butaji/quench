// A number's truthiness is whether it is neither 0 nor NaN: `x || d` of an int32 that may be 0, of a binary64 that may
// be NaN, and of an int32 or `undefined`; and an int32 or `undefined` compared with a Number for equality.
function Cell(initial) {
  this.value = initial || 7;
}
function pick(values, i) {
  return values[i];
}
const n = +process.argv[process.argv.length - 1];
var sum = 0, hits = 0, misses = 0;
for (var i = 0; i < n; i++) {
  var c = new Cell(i & 3);
  sum += c.value;
  var half = (i - 4) / 2;
  if (half) hits++;
  var ratio = 0 / (i & 1);
  if (!ratio) misses++;
}
var held = new Array(4);
held[0] = 1;
held[1] = 0;
held[2] = 2;
var some = 0;
for (var j = 0; j < 4; j++) {
  var v = pick(held, j);
  if (v) some++;
  if (v != j) some += 10;
  if (v === 2) some += 100;
}
console.log(sum, hits, misses, some);
