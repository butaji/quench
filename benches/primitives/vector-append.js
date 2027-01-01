var rounds = +scriptArgs[1];
var sum = 0;
for (var r = 0; r < rounds; ++r) {
  var list = [];
  for (var i = 1; i <= 1000; ++i) list.push(i);
  for (var j = 0; j < list.length; ++j) sum += list[j];
}
console.log(sum);
