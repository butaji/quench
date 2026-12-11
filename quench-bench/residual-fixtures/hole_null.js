// Among objects, `undefined` (a hole of `new Array(n)`) and `null` are words apart (`register_emit::UNDEFINED_WORD`):
// a strict equality tells them apart, a loose one and a truthiness test read them as one. Same-function sizes, a
// remainder index, narrowing past the fill loop's branch, and ToInt32 of an int32-or-undefined sum all take part.
function Blk(v) { this.v = v; }
var n = +process.argv[process.argv.length - 1];
var blocks = new Array(6), pool = new Array(6), nums = new Array(5);
for (var k = 0; k < 5; k++) { pool[k] = new Blk(k + 1); }
for (var k = 0; k < 3; k++) { nums[k] = k * 7; }
blocks[1] = null; blocks[2] = pool[2]; blocks[4] = pool[4];
var strict = 0, loose = 0, truthy = 0, undef = 0, s = 0;
for (var r = 0; r < n; r++) for (var i = 0; i < 30; i++) {
  var id = i % 6, b = blocks[id];
  if (b === null) strict = strict + 1;
  if (b == null) loose = loose + 1;
  if (b) truthy = truthy + 1;
  if (b === void 0) undef = undef + 1;
  if (b !== null && b !== void 0) s = (s + b.v) | 0;
  s = (s + (nums[i % 5] | 0)) | 0;
}
console.log("hole_null " + strict + " " + loose + " " + truthy + " " + undef + " " + s);
