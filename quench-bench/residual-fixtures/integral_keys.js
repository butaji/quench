// Element reads whose keys are integer sums and products past int32's range (an `Integer` key, no integrality test):
// negative keys, keys at or past the length, a product near int32's overflow, and a non-integral key that reads no
// element. Integral Numbers at run time (1.5 * 2 is 3) still hit their element. The argument n sizes the grid.
var n = +process.argv[process.argv.length - 1];
var rowSize = (n * 40 + 2) & 1023;
var size = rowSize * rowSize;
var grid = new Array(size);
for (var q = 0; q < size; q++) grid[q] = q * 0.5 + 0.25;

function corner(x, y) {
    var i0 = x | 0;
    var j0 = y | 0;
    var row = j0 * rowSize;
    var a = grid[i0 + row] + 0;
    var b = grid[i0 + 1 + row] + 0;
    return a + b;
}

function halfKey(k) {
    return grid[k * 0.5] + 0;
}

var total = 0;
var holes = 0;
for (var p = 0; p < 8; p++) {
    var v = corner(p * 3.9 - 1.5 + n, p - 4 + n);
    if (v === v) total += v; else holes++;
    console.log("corner " + p + " " + v);
}
console.log("corners " + total + " holes " + holes);
var wide = corner(1.5, 33554432 + n);
var past = corner(3.5, rowSize);
var last = corner(n + 0.5, rowSize - 1);
console.log("wide " + wide + " past " + past + " last " + last);

var halves = 0;
for (var h = 0; h < 8; h++) {
    var w = halfKey(h + n);
    if (w === w) halves += w;
    console.log("half " + h + " " + w);
}
console.log("halves " + halves);

function doubledSum(count) {
    var s = 0;
    for (var d = 0; d < count; d++) s += grid[(d * 1.5) * 2 + n] + 0;
    return s;
}
console.log("doubled " + doubledSum(6));
