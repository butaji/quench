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
function number(x) { switch (x) { case 5.0: return 1; case 1e3: return 2; case 0x10: return 3; case 4294967296: return 4; case 1.5: return 5; case -1: return 6; } return 0; }
same([5, 1000, 16, 2 ** 32, 3 / 2, -1, 10 / 2, 8].map(number).join(), "1,2,3,4,5,6,1,0");
function whole(x) { switch (x) { case 5.0: return 1; case 1e3: return 2; case 0x10: return 3; case 4294967296: return 4; case 1.5: return 5; } return 0; }
same([5, 1000, 16, 2 ** 32, 3 / 2, 10 / 2, 0.5 * 2000, 8].map(whole).join(), "1,2,3,4,5,1,2,0");
// A long text is joined late; a case still finds it.
const half = "z".repeat(300);
switch (half + half) { case 1: case 2: case 3: case "x": throw new Error("wrong case"); default: }
console.log("js switch ok");
