// A switch of many cases: the first match in order wins, with fall through, default, and constants set late.
const names = "A B C D E F G H I J".split(" "), out = [];
const say = (...x) => out.push(x.join(" "));
const A = Symbol("A"), B = Symbol("B"), C = Symbol("A"), D = "d", E = 5, F = A, G = NaN, H = -0, I = "long " + "text", J = 1e10;
function pick(v) {
  let r = "";
  switch (v) {
    case A: r += "A";
    case B: r += "B"; break;
    default: r += "none";
    case C: r += "C"; break;
    case D: return "D";
    case E: { let r = "inner"; return r; }
    case F: return "never";
    case G: return "never NaN";
    case H: r += "zero"; break;
    case I: r += "text"; break;
    case J: r += "big";
    case "last": r += "last";
  }
  return r;
}
for (let k = 0; k < 400; k++) {
  const got = [A, B, C, "d", 5, NaN, 0, -0, "long" + " text", 1e10, 10000000000, "last", null, undefined, true, 7, 23, Symbol("A"), {}, "5", 5n, "la" + "st"].map(pick).join();
  if (k === 0 || out[out.length - 1] !== got) say(got);
}
function late(v) {
  switch (v) { case 1: return "one"; case 2: return "two"; case 3: return 3; case 4: return 4; case 5: return 5; case 6: return 6; case 7: return 7; case 8: return 8; case LATE: return "late"; }
  return "past";
}
try { late(9); } catch (e) { say(e.name, late(2)); }
const LATE = 9;
say(late(9), late(10), late(1), late(9), late(8));
function local(X, v) {
  const K = X;
  switch (v) { case 1: return 1; case 2: return 2; case 3: return 3; case 4: return 4; case 5: return 5; case 6: return 6; case 7: return 7; case K: return "K"; default: return "no"; }
}
say(local(10, 10), local(11, 10), local(10, 11), local(11, 11));
function shadow(v) {
  switch (v) { case 1: case 2: case 3: case 4: case 5: case 6: case 7: return "low"; case E: return "E"; case 9: let E = 9; return E; }
}
try { shadow(12); } catch (e) { say(e.name); }
let sum = 0;
for (let i = 0; i < 5000; i++) switch (i & 15) { case 0: sum += 1; break; case 1: sum += 2; continue; case 2: case 3: sum += 3; case 4: sum += 4; break; case 5: break; case 6: sum += 6; break; case 7: sum += 7; break; case 8: sum += 8; break; default: sum += 100; }
say(sum);
const want = ["AB,B,C,D,inner,noneC,zero,zero,text,biglast,biglast,last,noneC,noneC,noneC,noneC,noneC,noneC,noneC,noneC,noneC,last",
  "ReferenceError two", "late past one late 8", "K no no K", "ReferenceError", "231538"];
console.log(out.join("\n") === want.join("\n") ? "js switch many ok" : out.join("\n"));
