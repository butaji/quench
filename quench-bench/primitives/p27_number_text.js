// OPS_PER_ITER=10000
// Primitive: Number::toString of doubles with a fraction (splay's `String(key)` for its payload strings). The
// shortest digits that read back as the value come from one pass of exact digit generation, as C's shortest
// round-trip printing does, not from formatting at every precision and parsing each text back.
// One op = one conversion of a value in [1, 2^20 + 1) with a nonzero 28-bit fraction; the checksum line is the last
// text (every engine's digits for all 12M-odd binary64 shapes were compared apart from this fixture).
var seed = 49734321;
function next() {
  seed ^= seed << 13;
  seed ^= seed >>> 17;
  seed ^= seed << 5;
  return seed;
}
function runIter() {
  var text = "";
  for (var k = 0; k < 10000; k++) {
    var whole = next() & 0xfffff;
    var fraction = (next() & 0xfffffff) | 1;
    text = String(1 + whole + fraction / 0x10000000);
  }
  return text;
}
const n = +process.argv[process.argv.length - 1];
var last = "";
for (var i = 0; i < n; i++) last = runIter();
console.log("p27_number_text " + last);
