// A field that held a fraction once may hold any other value later: the result is the one of the plain operation.
function V(x, y, z) { this.x = x; this.y = y; this.z = z; }
V.prototype.dot = function (w) { return this.x * w.x + this.y * w.y + this.z * w.z; };
V.prototype.less = function (w) { return this.x < w.x || this.y - w.y > 1; };
V.prototype.join = function (w) { return this.x + w.x; };
V.prototype.same = function () { return this.x; };
const vs = [new V(0.5, 0, 2.5), new V(0, 1, 0), new V(1, 0.75, 0), new V(-0, 0, 0.5)];
let s = 0, n = 0;
for (let i = 0; i < 300000; i++) {
  const p = vs[i & 3], q = vs[(i + 1) & 3];
  s += p.dot(q);
  if (p.less(q)) n++;
  p.join(q);
}
const say = (...xs) => console.log(xs.map((x) => (Object.is(x, -0) ? "-0" : typeof x === "bigint" ? x + "n" : String(x))).join(" "));
say(s, n);
const big = 9007199254740991, a = new V(3, 4, 5), w = new V("7", null, undefined);
say(a.same(), vs[3].same(), a.join(a), a.dot(a), Number.isInteger(a.dot(a)), [10, 20, 30, 40, 50][a.join(new V(-1, 0, 0))]);
say(a.join(w), w.join(a), a.dot(w), a.less(w), new V(true, 2, 3).dot(a));
say(new V(big, 0, 0).join(new V(1, 0, 0)), new V(big, 0, 0).dot(new V(3, 0, 0)), new V(-0, 0, 0).dot(new V(5, -1, -1)), new V(0, 0, 0).join(vs[3]));
say(new V(2n, 3n, 4n).dot(new V(5n, 6n, 7n)), new V(2n, 0, 0).join(new V(1n, 0, 0)), new V(2n, 0, 0).less(new V(3, 0, 0)));
try { new V(2n, 0, 0).join(a); say("no error"); } catch (e) { say(e.name); }
say(new V({ valueOf() { return 6; } }, 1, 1).dot(a), new V("a", 1, 1).join(new V("b", 1, 1)));
