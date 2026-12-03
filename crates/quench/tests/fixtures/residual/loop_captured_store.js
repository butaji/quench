// A loop that stores the captured variable its test reads: the bound is not one value over the loop, so it has no summary.
var width = 4;
function resize(a) {
    for (var i = 0; i < width; i++) { a[i] = i; width = 4; }
    return a;
}
var y = new Array(width);
var grown = resize(y);
