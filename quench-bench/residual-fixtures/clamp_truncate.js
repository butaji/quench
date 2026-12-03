// A Number clamped by comparisons (`if (x < 0.5) x = 0.5; else if (x > w + 0.5) x = w + 0.5`) is an interval, so
// `x | 0` is an int32 in `0..w` by truncation alone, and the index sums it feeds stay int32.
function Field() {
  var width, height, rowSize, size, dt = 0.1;
  function advect(b, d, d0, u, v, dt) {
    var Wdt0 = dt * width, Hdt0 = dt * height, Wp5 = width + 0.5, Hp5 = height + 0.5;
    for (var j = 1; j <= height; j++) {
      var pos = j * rowSize;
      for (var i = 1; i <= width; i++) {
        var x = i - Wdt0 * u[++pos];
        var y = j - Hdt0 * v[pos];
        if (x < 0.5) x = 0.5; else if (x > Wp5) x = Wp5;
        var i0 = x | 0; var i1 = i0 + 1;
        if (y < 0.5) y = 0.5; else if (y > Hp5) y = Hp5;
        var j0 = y | 0; var j1 = j0 + 1;
        var s1 = x - i0, s0 = 1 - s1, t1 = y - j0, t0 = 1 - t1;
        var row1 = j0 * rowSize, row2 = j1 * rowSize;
        d[pos] = s0 * (t0 * d0[i0 + row1] + t1 * d0[i0 + row2]) + s1 * (t0 * d0[i1 + row1] + t1 * d0[i1 + row2]);
      }
    }
    var sum = 0; for (var q = 0; q < size; q++) sum += d[q];
    console.log("clamp_truncate", b, sum);
  }
  var d, d0, u, v;
  function reset() {
    rowSize = width + 2; size = (width + 2) * (height + 2);
    d = new Array(size); d0 = new Array(size); u = new Array(size); v = new Array(size);
    for (var k = 0; k < size; k++) {
      d[k] = 0; d0[k] = (k * 7) & 15; u[k] = ((k * 5) & 15) * 3.3 - 25; v[k] = ((k * 3) & 7) * 9.1 - 31;
    }
  }
  this.resize = function (w, h) { width = w; height = h; reset(); };
  this.run = function () { advect(0, d, d0, u, v, dt); advect(1, d0, d, v, u, dt); };
  this.resize(8, 8);
}
var field = new Field();
field.resize(32, 32);
const n = +process.argv[process.argv.length - 1];
for (var r = 0; r < n; r++) field.run();
