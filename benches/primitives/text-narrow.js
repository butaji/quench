// RegExp: a part of a text of 16-bit units, all of whose letters are below 128, becomes a text with a byte for each. One step: one unit of 848.
function run(rounds) {
  var text = '\u20ac', sum = 0;
  for (var i = 0; i < 50; i++) text += 'abc 123 x_y (zz) 45,,';
  for (var r = 0; r < rounds; r++) {
    var part = text.slice(1 + r % 7, 849 + r % 7);
    sum = (sum + part.charCodeAt(r % 848)) & 0xfffffff;
  }
  return sum;
}
console.log(run(+scriptArgs[1]));
