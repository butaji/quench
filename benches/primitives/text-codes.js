// RegExp: the inner loop of a matcher for \d and [a-zA-Z], one character after the other.
function run(rounds) {
  var text = '', sum = 0;
  for (var i = 0; i < 400; i++) text += 'abc 123 x_y (zz) 45,,';
  text = text.substring(0, 8000);
  for (var r = 0; r < rounds; r++)
    for (var i = 0; i < 8000; i++) {
      var c = text.charCodeAt(i);
      if (c >= 48 && c <= 57) sum++;
      else if ((c | 32) >= 97 && (c | 32) <= 122) sum += 2;
    }
  return sum;
}
console.log(run(+scriptArgs[1]));
