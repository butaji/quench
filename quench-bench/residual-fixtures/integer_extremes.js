// Math.max, Math.min and Math.floor of integers past int32 (`Integer`s, a binary64 word each) are integers, not
// Numbers, so they key a growing array's store: crypto's `r.t = Math.max(this.t - n, 0)`, where an int32 sum leaves
// int32.
function Big() { this.t = 0; }
Big.prototype.grow = function (n) { this.t = this.t + n; };
var n = +process.argv[process.argv.length - 1] | 0;
var b = new Big(), a = [], s = 0;
for (var i = 0; i < n; i++) {
  b.grow((i * 3) & 7);
  var at = Math.floor(Math.min(Math.max(b.t - 9, 0), b.t + 9));
  a[at] = i;
  s = (s + a.length) | 0;
}
console.log("integer_extremes", s, b.t);
