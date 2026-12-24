// A bit operation with an integer in the source gives an integer; what it converts and refuses stays as it was.
var log = [];
function told(name, v) { return { valueOf: function () { log.push(name); return v; } }; }
function each(a, b) { return [a | 0, a & 255, a ^ 1, a << 2, a >> 1, 7 | a, 1 << a, (a | 0) ^ (b | 0), a | b].join(); }
function refused(a) { try { return a | 0; } catch (e) { return e.constructor.name; } }
var cases = [
  [1.9, "x", "1,1,0,4,0,7,2,1,1"], [-1.9, null, "-1,255,-2,-4,-1,-1,-2147483648,-1,-1"], [4294967296.5, "12", "0,0,1,0,0,7,1,12,12"],
  [2147483648, {}, "-2147483648,0,-2147483647,0,-1073741824,-2147483641,1,-2147483648,-2147483648"], [NaN, [3], "0,0,1,0,0,7,1,3,3"],
  [undefined, true, "0,0,1,0,0,7,1,1,1"], [9007199254740991, 1e300, "-1,255,-2,-4,-1,-1,-2147483648,-1,-1"]];
for (var r = 0; r < 3000; r++)
  for (var i = 0; i < cases.length; i++)
    if (each(cases[i][0], cases[i][1]) !== cases[i][2]) throw new Error("case " + i + " round " + r + ": " + each(cases[i][0], cases[i][1]));
if (refused(5n) !== "TypeError" || refused(Symbol()) !== "TypeError") throw new Error("not refused");
if ((told("a", 5) | 0) !== 5 || (3 & told("b", 2)) !== 2 || log.join() !== "a,b") throw new Error("order " + log.join());
var c = { v: 7.9 }; c.v |= 0; c.v <<= 3; c.v >>= 1;
if (c.v !== 28) throw new Error("assigned " + c.v);
console.log("js int bits ok");
