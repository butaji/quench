function spliceText(rounds) {
  var source = "0123456789abcdefghijklmnopqrstuvwxyz";
  var lengths = [7, 8, 9, 15, 16, 17, 31, 32];
  var sum = 0;
  for (var r = 0; r < rounds; ++r) {
    var n = lengths[r & 7], start = r & 3;
    var out = "item:" + source.slice(start, start + n);
    sum += out.length + out.charCodeAt(r % out.length);
  }
  return sum;
}
console.log(spliceText(+scriptArgs[1]));
