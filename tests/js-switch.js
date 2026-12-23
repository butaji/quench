// A switch on constants picks its case by hash: order, fall-through, default and equality stay those of ===.
function same(got, want) { if (got !== want) throw new Error("got " + got + ", want " + want); }
function pick(x) {
  switch (x) {
    case "a": return 1;
    case "b": case "c": return 2;
    case 5: return 3;
    case "a": return 9;
    default: return 0;
    case "zz": case 0: return 4;
    case "d": break;
  }
  return 7;
}
same(["a", "b", "c", 5, 5.0, "5", "d", "zz", 0, -0, null, undefined, NaN, true, {}, 5n, "z" + "z"].map(pick).join(), "1,2,2,3,3,0,7,4,4,4,0,0,0,0,0,0,4");
function fall(x) {
  let r = "";
  switch (x) { case "p": r += "p"; case "q": r += "q"; break; default: r += "d"; case "r": r += "r"; case "s": r += "s"; }
  return r;
}
same(["p", "q", "r", "s", "t"].map(fall).join(), "pq,q,rs,s,drs");
// A long text is joined late; a case still finds it.
const half = "z".repeat(300);
switch (half + half) { case 1: case 2: case 3: case "x": throw new Error("wrong case"); default: }
print("js switch ok");
