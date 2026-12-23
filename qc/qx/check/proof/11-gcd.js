function gcd(a, b) { return a === b ? a : a < b ? gcd(a, b - a) : gcd(a - b, b); }
console.log(gcd(1000003, 97));
