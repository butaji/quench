var rounds = +scriptArgs[1], sum = 0, links = [];
for (var i = 0; i < 64; ++i)
  links[i] = {scale: i % 5 + 1, offset: i + 3, value: 0};
for (var r = 0; r < rounds; ++r) {
  var x = sum % 4096;
  for (i = 0; i < 64; ++i) {
    var p = links[i];
    p.value = (p.scale * x + p.offset) % 4096;
    x = p.value;
  }
  sum += links[r % 64].value;
}
console.log(sum);
