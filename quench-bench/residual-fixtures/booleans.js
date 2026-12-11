// Boolean literals: a constant the build knows, a byte where paths or stores disagree (`true` and `false` into one
// field or variable), read by a branch with no test of its type.
function Options(shadows) {
  this.shadows = shadows;
  this.reflections = false;
  this.depth = 2;
}
Options.prototype.flip = function () { this.reflections = !this.reflections; };
const n = +process.argv[process.argv.length - 1];
const fast = new Options(n > 50), full = new Options(n > 5), plain = new Options(true);
var lit = 0, toggled = false;
for (let i = 0; i < n; i = (i + 1) | 0) {
  full.flip();
  if (full.reflections) lit = (lit + 1) | 0;
  if (fast.shadows || full.shadows) lit = (lit + 2) | 0;
  toggled = (i & 1) == 0 ? true : false;
}
console.log("booleans", lit, toggled ? 1 : 0, full.reflections ? 1 : 0, fast.depth, plain.shadows && !plain.reflections ? 1 : 0);
