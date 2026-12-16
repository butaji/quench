// Keep the four Boolean results live across the loop exit.
function lastComparison(left, right, n) {
  var eq, ne, strict, different;
  for (var i = 0; i < n; i++) {
    var a = left[i & 15], b = right[i & 15];
    eq = a == b;
    ne = a != b;
    strict = a === b;
    different = a !== b;
  }
  return eq | (ne << 1) | (strict << 2) | (different << 3);
}

function compare(left, right) {
  var sum = 0;
  for (var j = 1; j <= 16; j++) sum += j * lastComparison(left, right, 4096 + j);
  return sum;
}

var ints = [0, 1, -1, -2147483648, 2147483647, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17];
var doubles = [-0, 1, -1.5, -2147483648, 2147483648, NaN, Infinity, -Infinity,
               10.5, 11, 12, 13.5, 14, 15.5, 16, 17];
var tagged = ["0", true, "-1", null, undefined, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17];
console.log(compare(ints, ints), compare(ints, doubles), compare(doubles, ints),
            compare(doubles, doubles), compare(tagged, ints));
