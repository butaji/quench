// Loop-entry bounds proofs (2026-12-01): masked and remainder indices into fixed arrays, a dense store of
// objects and null, a plain field read, and the cases those proofs must not cover. Prints one line per case;
// every engine mode must match node.
function Box(v) { this.v = v; }
function masked(n) {
  var a = new Array(4), blocks = new Array(6), pool = new Array(6), s = 0;
  for (var k = 0; k < 4; k++) a[k] = 0;
  for (var k = 0; k < 6; k++) { pool[k] = new Box(k + 1); blocks[k] = pool[k]; }
  for (var i = 0; i < n; i++) {
    a[i & 3] = (a[i & 3] + i) | 0;
    var id = i % 6, b = blocks[id];
    blocks[id] = b === null ? pool[id] : null;
    if (b !== null) s = (s + b.v) | 0;
  }
  return [s, a.join(","), blocks.filter(function (x) { return x === null; }).length].join(" ");
}
function negativeRemainder(n) {
  var out = [];
  for (var i = 0; i < n; i++) { var r = (-i) % 3; out.push(1 / r === -Infinity ? "-0" : String(r)); }
  return out.slice(0, 6).join(",") + " " + out.length;
}
function getterGrows(n) {
  var a = [1, 2, 3, 4], grown = 0, o = {};
  Object.defineProperty(o, "v", { get: function () { if (a.length < 8) { a.push(a.length + 1); grown++; } return 1; } });
  var s = 0;
  for (var i = 0; i < n; i++) s = (s + a[i % 4] + o.v) | 0;
  return s + " " + a.length + " " + grown;
}
function shrinkInLoop(n) {
  var a = [5, 6, 7, 8], s = 0;
  for (var i = 0; i < n; i++) { var x = a[i & 3]; s = (s + (x === undefined ? 100 : x)) | 0; if (i === 500) a.length = 2; a[i & 1] = i; }
  return s + " " + a.length;
}
var n = 200000;
console.log("masked " + masked(n));
console.log("negativeRemainder " + negativeRemainder(n));
console.log("getterGrows " + getterGrows(n));
console.log("shrinkInLoop " + shrinkInLoop(n));
