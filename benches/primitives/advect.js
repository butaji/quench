/*
 * Copyright 2012 the V8 project authors. All rights reserved.
 * Copyright 2009 Oliver Hunt <http://nerget.com>.
 *
 * Permission is hereby granted, free of charge, to any person obtaining a
 * copy of this software and associated documentation files (the "Software"),
 * to deal in the Software without restriction, including without limitation
 * the rights to use, copy, modify, merge, publish, distribute, sublicense,
 * and/or sell copies of the Software, and to permit persons to whom the
 * Software is furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice shall be included in
 * all copies or substantial portions of the Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 * IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 * FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
 * AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 * LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
 * FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS
 * IN THE SOFTWARE.
 */
function run(rounds) {
  var width = 128, height = 128, stride = 130, size = stride * 130, banks = 4;
  var out = new Array(size), source = [], u = [], v = [];
  for (var b = 0; b < banks; ++b) {
    source[b] = new Array(size); u[b] = new Array(size); v[b] = new Array(size);
    for (var y0 = 0; y0 < 130; ++y0) for (var x0 = 0; x0 < 130; ++x0) {
      var at = x0 + y0 * stride;
      source[b][at] = ((17 * x0 + 31 * y0 + 13 * b) % 251) / 256;
      u[b][at] = ((3 * x0 + 5 * y0 + 7 * b) % 17 - 8) / 64;
      v[b][at] = ((5 * x0 + 2 * y0 + 11 * b) % 19 - 9) / 64;
    }
  }
  for (var q = 0; q < size; ++q) out[q] = 0;
  function setBnd(b, x) {
    if (b === 1) {
      var i;
      for (i = 1; i <= width; ++i) { x[i] = x[i + stride]; x[i + (height + 1) * stride] = x[i + height * stride]; }
      for (var j = 1; i <= height; ++i) { x[j * stride] = -x[1 + j * stride]; x[(width + 1) + j * stride] = -x[width + j * stride]; }
    } else if (b === 2) {
      for (var k = 1; k <= width; ++k) { x[k] = -x[k + stride]; x[k + (height + 1) * stride] = -x[k + height * stride]; }
      for (var l = 1; l <= height; ++l) { x[l * stride] = x[1 + l * stride]; x[(width + 1) + l * stride] = x[width + l * stride]; }
    } else {
      for (var m = 1; m <= width; ++m) { x[m] = x[m + stride]; x[m + (height + 1) * stride] = x[m + height * stride]; }
      for (var n = 1; n <= height; ++n) { x[n * stride] = x[1 + n * stride]; x[(width + 1) + n * stride] = x[width + n * stride]; }
    }
    var edge = (height + 1) * stride;
    x[0] = 0.5 * (x[1] + x[stride]);
    x[edge] = 0.5 * (x[1 + edge] + x[height * stride]);
    x[width + 1] = 0.5 * (x[width] + x[width + 1 + stride]);
    x[width + 1 + edge] = 0.5 * (x[width + edge] + x[width + 1 + height * stride]);
  }
  function advect(d, d0, velU, velV) {
    var wdt0 = 0.1 * width, hdt0 = 0.1 * height, wp5 = width + 0.5, hp5 = height + 0.5;
    for (var j = 1; j <= height; ++j) {
      var pos = j * stride;
      for (var i = 1; i <= width; ++i) {
        var x = i - wdt0 * velU[++pos], y = j - hdt0 * velV[pos];
        if (x < 0.5) x = 0.5; else if (x > wp5) x = wp5;
        var i0 = x | 0, i1 = i0 + 1;
        if (y < 0.5) y = 0.5; else if (y > hp5) y = hp5;
        var j0 = y | 0, j1 = j0 + 1;
        var s1 = x - i0, s0 = 1 - s1, t1 = y - j0, t0 = 1 - t1;
        var row1 = j0 * stride, row2 = j1 * stride;
        d[pos] = s0 * (t0 * d0[i0 + row1] + t1 * d0[i0 + row2]) + s1 * (t0 * d0[i1 + row1] + t1 * d0[i1 + row2]);
      }
    }
    setBnd(0, d);
  }
  var sum = 0;
  for (var r = 0; r < rounds; ++r) {
    var bank = r % banks;
    advect(out, source[bank], u[bank], v[bank]);
    var index = (r % width + 1) + (((r / width) | 0) % height + 1) * stride;
    sum += Math.floor(out[index] * 1000000 + 0.5);
  }
  return sum;
}
console.log(run(+scriptArgs[1]));
