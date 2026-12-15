// forms: Specialized
// A getter whose body makes closures runs as an environment activation of its read
// (`activate_getter_in_lane`), as its plain call would: its closures see its captures and
// locals, a closure it returns outlives it, and a throw leaves through the read.

const out = [];
const make = (items, tag) => { let error; return {
  get error() { if (!error) error = items.map((x) => tag + x).filter((s) => s.length > 1); return error; },
  set error(e) { error = e; },
  get later() { const k = tag; return () => k + items.length; },
}; };
for (let round = 0; round < 3; round++) {
  const r = make([1, 2, 3], "t" + round);
  out.push(r.error.join(), r.error.length, r.later(), r.error === r.error);
  r.error = ["x"]; out.push(r.error.join());
}
class Holder { constructor(v) { this.v = v; } get doubled() { const f = (n) => n * 2; return [this.v].map(f)[0]; } }
const hs = [new Holder(2), new Holder(5)];
for (let i = 0; i < 3; i++) out.push(hs[i & 1].doubled);
const thrower = { get bad() { const f = () => { throw new Error("from getter"); }; return f(); } };
try { thrower.bad; } catch (e) { out.push(e.message); }
print(out.join("|"));
// expect: t01,t02,t03|3|t03|true|x|t11,t12,t13|3|t13|true|x|t21,t22,t23|3|t23|true|x|4|10|4|from getter
