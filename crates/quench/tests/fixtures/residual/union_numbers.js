function Solid(g) { this.color = 1; this.gloss = g; }
function Chess(g) { this.gloss = g; this.density = 0.5; }
var n = process.argv.length > 2 ? 3 : 2;
var all = [new Solid(n / 4 + 1), new Chess(n - 1)];
var sum = 0;
for (var i = 0; i < 6; i++) sum += all[i & 1].gloss % 1.25 - (i * 0.75) % 2;
console.log(sum);
