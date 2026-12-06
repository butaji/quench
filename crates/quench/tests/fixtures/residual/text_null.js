// Equalities of texts with null and of two texts the kinds decide, and parseInt of a text in a radix the build holds.
function setKey(N, E) {
  if (N != null && E != null && N.length > 0) return N.length + E.length;
  return -1;
}
function same(a, b) {
  if (a === b) return 1;
  return 0;
}
var n = process.argv.length & 1;
console.log(setKey("a5261939", "10001") + n, same("ab", "ab"), parseInt("10001", 16) + n, parseInt("ff", 16), parseInt("z", 36));
