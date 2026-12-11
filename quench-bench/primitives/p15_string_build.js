// OPS_PER_ITER=960000
// Primitive: string building and comparison as in earley-boyer's symbol and string handling: short
// concatenations in a loop, equality and ordering, substring, and charCodeAt reads from a char-built name.
// One op = one concatenation, substring, character creation, comparison or charCodeAt read (24 per round,
// length reads not counted), 40000 rounds.
function sc_charOf(n) {
  return String.fromCharCode(97 + n % 26);
}
function runIter() {
  var acc = 0;
  for (var r = 0; r < 40000; r++) {
    var s = "";
    for (var k = 0; k < 8; k++) s = s + sc_charOf(r + k * 3);
    var head = s.substring(0, 4);
    var tail = s.substring(4);
    var joined = head + tail;
    if (joined === s) acc = (acc + 1) | 0;
    if (head === tail) acc = (acc + 2) | 0;
    if (head < tail) acc = (acc + s.length) | 0;
    acc = (acc + s.charCodeAt(r & 7)) | 0;
    acc = (acc + joined.charCodeAt(7 - (r & 7))) | 0;
    acc = (acc + head.length + tail.length) | 0;
  }
  return acc;
}
const n = +process.argv[process.argv.length - 1];
var sum = 0;
for (var i = 0; i < n; i++) sum = (sum + runIter()) | 0;
console.log("p15_string_build " + sum);
