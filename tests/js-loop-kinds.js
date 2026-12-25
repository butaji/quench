const N = 60000;
const is = (what, got, want) => { if (!Object.is(got, want)) throw new Error(what + ': ' + String(got) + ' is not ' + String(want)); };
const calls = {};
const once = (what, f) => { calls[what] = 0; return f; };

let top = 0;
for (let i = 0; i < N; i++) top = (top + i) | 0;
is('top-level for', top, 1799970000);

is('for', once('for', () => { let n = 0; for (let i = 0; i < N; i++) n++; return n; })(), N);
is('while', (() => { let n = 0; while (n < N) n++; return n; })(), N);
is('do', (() => { let n = 0; do n++; while (n < N); return n; })(), N);

let tested = 0, stepped = 0, ran = 0;
for (let i = 0; (tested++, i < N); stepped++, i++) ran++;
is('tests run once a round', tested, N + 1);
is('steps run once a round', stepped, N);
is('bodies run once a round', ran, N);
let asked = 0, done = 0;
do done++; while ((asked++, done < N));
is('do asks once a round', asked, N);

is('return a value', (() => { for (let i = 0; ; i++) if (i === N) return i * 2; })(), N * 2);
is('return nothing', (() => { for (let i = 0; ; i++) if (i === N) return; })(), undefined);
is('return null', (() => { let i = 0; while (true) if (i++ === N) return null; })(), null);
is('break', (() => { let i = 0; for (;;) { if (i === N) break; i++; } return i; })(), N);

is('break out of an outer loop', (() => {
  let rounds = 0;
  outer: for (let a = 0; a < 3; a++) { rounds++; for (let i = 0; ; i++) if (i === N) break outer; }
  return rounds;
})(), 1);
is('continue an outer loop', (() => {
  let past = 0, rounds = 0;
  outer: for (let a = 0; a < 3; a++) { rounds++; let i = 0; while (true) { if (i++ === N) continue outer; } past++; }
  return rounds * 10 + past;
})(), 30);
is('continue its own label', (() => { let n = 0; me: for (let i = 0; i < N; i++) { if (i & 1) continue me; n++; } return n; })(), N / 2);
is('leave a labelled block', (() => { let n = 0; b: { for (;;) if (n++ === N) break b; n = -1; } return n; })(), N + 1);

const kept = [];
for (let i = 0; i < N; i++) if (i % 20000 === 0) kept.push(() => i++);
is('each round has its own variable', kept.map((f) => (f(), f())).join(), '1,20001,40001');

is('a throw leaves the loop', (() => { let i = 0; try { for (;;) if (i++ === N) throw i; } catch (e) { return e; } })(), N + 1);
is('finally runs', (() => { let n = 0; try { while (true) if (n++ === N) return 'r' + n; } finally { n = -1; } })(), 'r' + (N + 1));

function* counting(n) { for (let i = 0; i < n; i++) yield i; }
let given = 0;
for (const v of counting(N)) given += v;
is('a generator loop', given, 1799970000);

function nested(depth, n) { let s = 0; for (let i = 0; i < n; i++) { s++; if (i === n >> 1 && depth) s += nested(depth - 1, n); } return s; }
is('the same loop running twice', nested(3, N), 4 * N);

class Counter { constructor() { this.n = 0; } run(k) { for (var i = 0; i < k; i++) this.n += arguments.length; return this; } }
is('this and arguments', new Counter().run(N, 1).n, 2 * N);
is('eval', eval('let q = 0; for (let i = 0; i < N; i++) q += 2; q'), 2 * N);
is('the value of an eval loop', eval('for (var z = 0; z < N; z++) z * 2;'), (N - 1) * 2);
with ({ w: 0 }) { for (var j = 0; j < N; j++) w++; is('with', w, N); }

is('nested loops', (() => { let s = 0; for (let a = 0; a < 300; a++) for (let b = 0; b < 300; b++) { let c = 0; do s += c; while (++c < 3); } return s; })(), 270000);
is('kinds change midway', (() => { let x = 0; for (let i = 0; i < N; i++) { if (i === 50000) x = '' + x; x += 1; } return x.length; })(), 5 + 10000);
is('quotients, whole and not', (() => { let s = 0; for (let i = 0; i <= N; i++) s += i / 4; return s; })(), 450007500);
is('a quotient of minus zero', (() => { let q = 1; for (let i = -N; i <= 0; i++) q = i / 3; return 1 / q; })(), Infinity);
is('a negative zero quotient', (() => { let q = 1; for (let i = N; i >= 0; i--) q = i / -3; return 1 / q; })(), -Infinity);
is('a quotient as an index', (() => { const a = [5, 6, 7]; let s = 0; for (let i = 0; i < N; i++) { const q = (i % 6) / 2, v = a[q]; if (v !== undefined) s += v; s += q; } return s; })(), 255000);
is('a quotient as text', (() => { let t = ''; for (let i = 0; i < N; i++) { const q = i / 2; if (i > N - 4) t += q + ' '; } return t; })(), '29998.5 29999 29999.5 ');
console.log('js hot loop ok');
