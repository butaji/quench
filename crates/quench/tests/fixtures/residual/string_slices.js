// substring of a run-time string between Number bounds, fromCharCode of a Number unit, charCodeAt at a Number index.
var s = "abcdefgh", out = [];
for (var i = 0; i < 6; i++) {
  var p = Math.floor(i * 1.7);
  var c = String.fromCharCode((s.charCodeAt(p) + i * 3.0) % 128);
  out.push(s.substring(0, p) + c + s.substring(p + 1, s.length) + "|" + s.substring(p) + "|" + s.substring(9, p - 2));
}
console.log(out.join(","));
