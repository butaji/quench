class A { constructor(o, p) { this.options = o; this.pre = p; }
  f() { return [this.options.loose, this.options.includePrerelease, this.pre.length]; } }
const opts = [Object.freeze({}), Object.freeze({ loose: true }), { includePrerelease: 1 }, Object.create({ loose: 'inh' }), { get loose() { return 'g'; } }];
const pres = [[], [1, 2], 'abc', [1, , 3]];
const out = [];
for (let i = 0; i < 3000; i++) { const a = new A(opts[i % opts.length], pres[i % pres.length]); const r = a.f(); if (i > 2980) out.push(JSON.stringify(r)); }
console.log(out.join(' '));
function lens(s, a) { let t = 0; for (let i = 0; i < 2000; i++) t += s.length + a.length; return t; }
console.log(lens('hello', [1, 2, 3]), lens('', []));
function fl(x) { return x.length; }
let t = 0; for (let i = 0; i < 3000; i++) t += fl(i & 1 ? 'ab' : [1, 2, 3]); console.log(t, fl(function (a, b) {}), fl({ length: 7 }));
