// Values of several kinds in one place (a pair's car): each use reads the word's tag.
function Pair(car, cdr) { this.car = car; this.cdr = cdr; }
function Other() { this.car = 0; }
var list = new Pair(new Pair(2, null), new Pair(1, new Pair(-0, new Pair(NaN, new Pair("ab", new Pair("",
  new Pair(true, new Pair(false, new Pair(new Other(), new Pair(7.5, null))))))))));
var out = "";
for (var round = 0; round < 3; round++) {
  for (var p = list; p !== null; p = p.cdr) {
    var v = p.car;
    out += typeof v === "number" ? "n" : typeof v === "string" ? "s" : typeof v === "boolean" ? "b" : "o";
    out += (v === 0 ? "z" : "") + (v === 7.5 ? "f" : "") + (v === "ab" ? "a" : "") + (v === "" ? "e" : "");
    out += (v === true ? "T" : "") + (v === false ? "F" : "") + (v instanceof Pair ? "P" : "");
    out += (v !== v ? "N" : "") + ",";
  }
  out += ";";
}
console.log(out);
