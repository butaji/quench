// A dynamic word that holds strings, Numbers and objects: its strings compare by their units, and a field the program
// stored on `String.prototype` reads as that method where the word holds a string, else as `undefined`.
String.prototype.shown = function () {
  if (this.charAt(0) === "~") return this.slice(1);
  else return this.toString();
};
function Pair(car, cdr) { this.car = car; this.cdr = cdr; }
function show(o) {
  if (o === null) return "()";
  else if (o === true) return "#t";
  else if (typeof o === "function") return "#<procedure>";
  else if (o.shown) return o.shown();
  else return o.toString();
}
var list = new Pair(new Pair("~equal", new Pair(new Pair("x", null), null)),
  new Pair(new Pair("~equal", new Pair(new Pair(3, null), null)), new Pair(new Pair(1.5, null), null)));
var equal = 0, other = 0, out = "";
for (var round = 0; round < 3; round++) {
  for (var at = list; at !== null; at = at.cdr) {
    var term = at.car;
    if (term.car === "~equal" && term.cdr.car instanceof Pair) equal++;
    else other++;
    out += show(term.car) + ",";
  }
  out += show(null) + show(round) + ";";
}
console.log(equal, other, out);
