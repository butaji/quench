// RegExp: a pattern that begins with one of a set of characters, in texts that have none of them. One step: one character of 300.
function run(rounds) {
  var base = '', texts = [], sum = 0;
  for (var i = 0; i < 16; i++) base += 'abc 123 x_y (zz) 45,,';
  for (var k = 0; k < 7; k++) texts.push(base.substring(k * 3, k * 3 + 300));
  var re = /[A-F#;<>]\d/;
  for (var r = 0; r < rounds; r++) {
    var m = re.exec(texts[r % 7]);
    sum = (sum + (m === null ? 1 : m.index)) & 0xfffffff;
  }
  return sum;
}
console.log(run(+scriptArgs[1]));
