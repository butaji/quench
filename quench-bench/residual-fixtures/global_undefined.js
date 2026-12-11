function find(a, k) { for (var i = 0; i < a.length; i++) if (a[i].k === k) return a[i]; return undefined; }
function E(k) { this.k = k; }
var n = +process.argv[process.argv.length - 1], a = [], hits = 0;
for (var i = 0; i < 16; i++) a.push(new E(i * 2));
for (var r = 0; r < n; r++) { if (find(a, r & 31) !== undefined) hits++; }
console.log("global_undefined", hits);
