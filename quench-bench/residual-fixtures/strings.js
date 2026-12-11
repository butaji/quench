// Strings that differ by path are one string value, a pointer to its length and bytes: a parameter several calls pass
// different texts, a variable a branch sets, a field of built texts; each prints as its text.
function Level(rank, name) {
  this.rank = rank;
  this.name = name;
}
function Named(name) {
  this.name = name;
}
function label(n) {
  var s = "small";
  if (n > 2) s = "large";
  return s;
}
const n = +process.argv[process.argv.length - 1];
var levels = [new Level(0, "required"), new Level(1, "strong"), new Level(2, "weak")];
var total = 0;
var last = new Named("none");
for (var i = 0; i < n; i++) {
  var named = new Named("item" + i);
  if ((i & 3) == 1) last = named;
  total += levels[i & 1].rank;
}
console.log(levels[0].name, levels[2].name, label(1), label(n), last.name, total);
console.log(n > 3 ? "many" : "few");
