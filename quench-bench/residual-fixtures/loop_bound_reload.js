// A loop whose bound is a captured variable the head loads (width), with a body that loads another capture (rowSize)
// into the same register: the fast copy's back edge reruns the head's load, so the test reads the bound.
function Field() {
  var width, height, rowSize, size;
  function advect(d, d0, u) {
    for (var j = 1; j <= height; j++) {
      var pos = j * 18;
      for (var i = 1; i <= width; i++) {
        var j0 = u[++pos];
        d[pos] = rowSize;
      }
    }
    var s0 = 0, s1 = 0, c = 0, lo = 99999, hi = -1; for (var q = 0; q < size; q++) { s0 += d[q]; s1 += d[q] * q; if (d[q] != 0) { c++; if (q < lo) lo = q; if (q > hi) hi = q; } } console.log('loop_bound_reload ' + s0 + ' ' + s1 + ' ' + c + ' ' + lo + ' ' + hi);
  }
  var d, d0, u;
  function reset() {
    rowSize = width + 2; size = (width + 2) * (height + 2);
    d = new Array(size); d0 = new Array(size); u = new Array(size);
    for (var k = 0; k < size; k++) { d[k] = 0; d0[k] = k; u[k] = (k * 3) & 7; }
  }
  this.res = function (w, h) { width = w; height = h; reset(); };
  this.run = function () { advect(d, d0, u); };
  this.res(8, 8);
}
var f = new Field();
f.res(16, 16);
var n = +process.argv[process.argv.length - 1];
for (var r = 0; r < n; r++) f.run();
