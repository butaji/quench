// Calls whose answer nothing reads do what they must: a sticky search still moves `lastIndex`, which the sticky
// `replace` read after them starts at; a `split`, a plain literal's call and a global `replace` leave the sticky
// literal's as it was.
function run() {
  var sticky = /a/y, plain = /c/, global = /a/g;
  var seen = "";
  for (var i = 0; i < 3; i++) {
    sticky.exec("aab");
    seen += "aab".replace(sticky, "x") + ",";
    "aab".replace(sticky, "");
    seen += "aab".replace(sticky, "x") + ",";
    "aab".split(sticky);
    "cc".replace(plain, "");
    plain.exec("c");
    "aab".replace(global, "");
    "aab".match(global);
    seen += "aab".replace(sticky, "x") + ";";
  }
  return seen;
}
console.log(run());
