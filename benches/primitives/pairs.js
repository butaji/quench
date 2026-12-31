var rounds = Number(scriptArgs[1] || "0");
var checksum = 0;
for (var round = 0; round < rounds; round++) {
  var points = [];
  var a = round % 97, b = round % 89, c = round % 101;
  for (var i = 0; i < 16; i++) {
    points[i] = [
      (i * 17 + a * 3) % 97 - 48,
      (i * i * 5 + b * 7) % 89 - 44,
      (i * 11 + c * c * 3) % 101 - 50
    ];
  }
  for (var j = 0; j < 16; j++) {
    var p = points[j];
    for (var k = j + 1; k < 16; k++) {
      var q = points[k];
      var dx = p[0] - q[0], dy = p[1] - q[1], dz = p[2] - q[2];
      checksum += dx * dx + dy * dy + dz * dz;
    }
  }
}
console.log(checksum);
