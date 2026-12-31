// RegExp: a pattern that begins with a fixed character (`#`), executed on texts of 300 bytes where that character is absent, so it mostly doesn't match.
function run(rounds) {
  var base = '', texts = [], sum = 0;
  for (var i = 0; i < 16; i++) base += 'abc 123 x_y (zz) 45,,';
  for (var k = 0; k < 7; k++) texts.push(base.substring(k * 3, k * 3 + 300));
  var re = /#\d/;
  for (var r = 0; r < rounds; r++) {
    var m = re.exec(texts[r % 7]);
    sum = (sum + (m === null ? 1 : m.index)) & 0xfffffff;
  }
  return sum;
}
console.log(run(+scriptArgs[1]));
