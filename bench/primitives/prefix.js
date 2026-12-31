function search(rounds) {
  var text = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaabaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaac", needle = "aaaaaaaaaaaaaaab";
  var sum = 0;
  for (var r = 0; r < rounds; ++r)
    sum += text.indexOf(needle, r % 96) + 1;
  return sum;
}
console.log(search(+scriptArgs[1]));
