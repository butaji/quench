function carrySum(rounds) {
  var digits = new Array(64);
  for (var i = 0; i < 64; ++i) digits[i] = i * 17 + 1;
  var sum = 0;
  for (var r = 0; r < rounds; ++r) {
    var carry = r & 255;
    for (i = 0; i < 64; ++i) {
      var x = digits[i] * 257 + carry;
      digits[i] = x & 65535;
      carry = x >>> 16;
    }
    sum += digits[r & 63] + carry;
  }
  return sum;
}
console.log(carrySum(+scriptArgs[1]));
