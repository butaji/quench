// A constructor whose arrows read its `this` constructs in place; one whose arrows read
// `new.target`, `arguments` or call `super` keeps each of those exact.
class Range {
  constructor(s) {
    this.raw = s;
    this.set = s.split('|').map(r => this.part(r)).filter(c => c.length > 1);
  }
  part(r) { return r + '!'; }
}
class Target {
  constructor() { this.seen = [1].map(() => new.target === Target); }
}
function Args(a, b) { this.n = (() => arguments.length)(); this.f = [0].map(() => this); }
class Base { tag() { return 'base'; } }
class Child extends Base {
  constructor() { super(); this.t = [0].map(() => super.tag())[0]; }
}
class Early {
  constructor(v) { if (v < 0) return { early: v }; this.v = [v].map(x => x + this.k())[0]; }
  k() { return 10; }
}
let total = 0, seen = 0, args = 0, tags = '', early = 0;
for (let k = 0; k < 3000; k++) {
  const r = new Range('a|bb|c|dd');
  total += r.set.length + (r instanceof Range ? 1 : 0);
  seen += new Target().seen[0] ? 1 : 0;
  const a = new Args(k, 1, 2);
  args += a.n + (a.f[0] === a ? 1 : 0);
  if (k % 1000 === 0) tags += new Child().t;
  const e = new Early(k % 7 - 1);
  early += e.early !== undefined ? 100 : e.v;
}
console.log(total, seen, args, tags, early);
class Sub extends Target {}
console.log(new Sub().seen[0], new Range('x|yy').set.join(','));
