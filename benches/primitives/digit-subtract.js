// Crypto, `bnpSubTo`: one long number less another, 28 bits a digit, with borrow. One step: one digit.
var DM = 0xfffffff, T = 40;

function subTo(x, y, r) {
  var x_array = x.array, y_array = y.array, r_array = r.array, i = 0, c = 0;
  while (i < T) {
    c += x_array[i] - y_array[i];
    r_array[i++] = c & DM;
    c >>= 28;
  }
  return c;
}

var x = {array: []}, y = {array: []}, r = {array: []}, sum = 0, rounds = +scriptArgs[1];
for (var i = 0; i < T; i++) {
  x.array[i] = (i * 7654321 + 12345) & DM;
  y.array[i] = (i * 1234567 + 89) & DM;
}
for (var k = 0; k < rounds; k++) {
  y.array[k % T] = (k * 7654321) & DM;
  sum = (sum + subTo(x, y, r) + r.array[k * 7 % T]) & DM;
}
console.log(sum);
