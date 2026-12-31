function erase(rounds) {
  var input = ["first,last,email,city", "no separator", ",a,,,b,,,c,",
               "0123456789abcdef,0123456789abcdef,0123456789abcdef"];
  var sum = 0, comma = /,/g;
  for (var r = 0; r < rounds; ++r) {
    var out = input[r & 3].replace(comma, "");
    sum += out.length + out.charCodeAt(r % out.length);
  }
  return sum;
}
console.log(erase(+scriptArgs[1]));
