const x = [1n, 2n];
function* halves(n) { while (n > 1) { n = Math.floor(n / 2); yield n; } }
console.log(String(x[0] + x[1]), "n" + x.length);
console.log(halves(10).map((n) => n + 1).toArray().join(" "));
