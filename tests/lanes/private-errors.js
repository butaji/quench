// Invalid private-name access and declaration, in V8's wording, each run past the lane threshold.
class C {
  #m() { return 1; }
  get #g() { return 2; }
  set #s(v) {}
  #f = 1;
  static m(o) { return o.#m(); }
  static g(o) { return o.#g; }
  static sg(o) { o.#g = 1; }
  static s(o) { return o.#s; }
  static f(o) { return o.#f; }
  static w(o) { o.#f = 1; }
  static wm(o) { o.#m = 1; }
  static dw(o) { [o.#f] = [2]; }
  static dg(o) { [o.#g] = [1]; }
}
class S {
  static #sm() { return 1; }
  static get #sa() { return 2; }
  static #sf = 3;
  static cm(o) { return o.#sm(); }
  static ca(o) { return o.#sa; }
  static sf(o) { return o.#sf; }
}
class I { #x = 1; static has(o) { return #x in o; } }
class Base { constructor(o) { return o; } }
class Dup extends Base { #x = 1; }
class DupM extends Base { #m() {} }
function attempt(f) {
  try { return String(f()); } catch (e) { return `${e.constructor.name}: ${e.message}`; }
}
const cases = [
  ['method on other', () => C.m({})],
  ['getter on other', () => C.g({})],
  ['setter-less write on other', () => C.sg({})],
  ['setter read on other', () => C.s({})],
  ['field read on other', () => C.f({})],
  ['field write on other', () => C.w({})],
  ['method write on other', () => C.wm({})],
  ['getter-less write', () => C.sg(new C())],
  ['method write on instance', () => C.wm(new C())],
  ['destructured field write on other', () => C.dw({})],
  ['destructured getter write', () => C.dg(new C())],
  ['field read through proxy', () => C.f(new Proxy(new C(), {}))],
  ['static method on other', () => S.cm({})],
  ['static getter on other', () => S.ca({})],
  ['static field on other', () => S.sf({})],
  ['brand in primitive', () => I.has(1)],
  ['brand in object', () => I.has({})],
  ['duplicate field', () => { const o = {}; new Dup(o); return new Dup(o); }],
  ['duplicate method', () => { const o = {}; new DupM(o); return new DupM(o); }],
];
const out = [];
for (const [name, run] of cases) {
  let last = '';
  for (let i = 0; i < 1100; i++) last = attempt(run);
  out.push(`${name}: ${last}`);
}
console.log(out.join('\n'));
