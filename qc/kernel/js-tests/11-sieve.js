// => 669
// AWFY Sieve, a JS port of bench/awfy/sieve.lua
function sieve(flags, size) {
  var primeCount = 0;
  for (var i = 2; i <= size; i++) { if (flags[i - 1]) { primeCount++; for (var k = i + i; k <= size; k += i) flags[k - 1] = false; } }
  return primeCount;
}
var flags = []; for (var i = 0; i < 5000; i++) flags.push(true); print(sieve(flags, 5000));
