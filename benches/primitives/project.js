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
  var width = 128, height = 128, stride = 130, size = stride * 130, iterations = 20;
  var u = new Array(size), v = new Array(size), p = new Array(size), div = new Array(size);
  for (var y = 0; y < 130; ++y) for (var x = 0; x < 130; ++x) {
    var at = x + y * stride;
    u[at] = ((3 * x + 7 * y) % 31 - 15) / 64;
    v[at] = ((11 * x + 5 * y) % 37 - 18) / 64;
    p[at] = 0; div[at] = 0;
  }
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
  function linSolve(x, x0, a, c) {
    var invC = 1 / c;
    for (var k = 0; k < iterations; ++k) {
      for (var j = 1; j <= height; ++j) {
        var lastRow = (j - 1) * stride, currentRow = j * stride, nextRow = (j + 1) * stride;
        var lastX = x[currentRow]; ++currentRow;
        for (var i = 1; i <= width; ++i)
          lastX = x[currentRow] = (x0[currentRow] + a * (lastX + x[++currentRow] + x[++lastRow] + x[++nextRow])) * invC;
      }
      setBnd(0, x);
    }
  }
  function project() {
    var h = -0.5 / Math.sqrt(width * height);
    for (var j = 1; j <= height; ++j) {
      var row = j * stride, previousRow = (j - 1) * stride;
      var prevValue = row - 1, currentRow = row, nextValue = row + 1, nextRow = (j + 1) * stride;
      for (var i = 1; i <= width; ++i) {
        div[++currentRow] = h * (u[++nextValue] - u[++prevValue] + v[++nextRow] - v[++previousRow]);
        p[currentRow] = 0;
      }
    }
    setBnd(0, div); setBnd(0, p);
    linSolve(p, div, 1, 4);
    var wScale = 0.5 * width, hScale = 0.5 * height;
    for (var j = 1; j <= height; ++j) {
      var prevPos = j * stride - 1, currentPos = j * stride, nextPos = j * stride + 1;
      var prevRow = (j - 1) * stride, currentRow = j * stride, nextRow = (j + 1) * stride;
      for (var i = 1; i <= width; ++i) {
        u[++currentPos] -= wScale * (p[++nextPos] - p[++prevPos]);
        v[currentPos] -= hScale * (p[++nextRow] - p[++prevRow]);
      }
    }
    setBnd(1, u); setBnd(2, v);
  }
  var sum = 0;
  for (var r = 0; r < rounds; ++r) {
    project();
    var x = r % width + 1, y = (((r / width) | 0) % height) + 1, at = x + y * stride;
    sum += Math.floor(u[at] * 1000000 + 0.5) + Math.floor(v[at] * 1000000 + 0.5);
  }
  return sum;
}
console.log(run(+scriptArgs[1]));
