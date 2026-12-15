// forms: Specialized

const o = [];
const base = { inherited: 'inh', get g() { return this === p1 ? 'proxy' : this === t1 ? 'target' : 'other'; } };
const t1 = Object.create(base); t1.a = 1; t1.s = 'str'; t1[Symbol.for('k')] = 'sym';
Object.defineProperty(t1, 'ro', { value: 5, writable: false, configurable: false });
const p1 = new Proxy(t1, {});
function reads(p, n) { let r = ''; for (let i = 0; i < n; i++) { r = [p.a, p.s, p.inherited, p.missing, p.g, p.ro, p.length].join(); } return r; }
o.push(reads(p1, 5));
const pp = new Proxy(new Proxy(t1, {}), {});
o.push(reads(pp, 5));
function ret(p) { return p.a; }
function ret2(p) { return p.g; }
let acc = 0; for (let i = 0; i < 100; i++) acc += ret(p1) + (ret2(p1) === 'proxy' ? 1 : 0);
o.push(acc);
// array and function and class targets
const pa = new Proxy([1, 2, 3], {});
function arr(n) { let s = 0; for (let i = 0; i < n; i++) s += pa[1] + pa.length; return s; }
o.push(arr(10));
const pf = new Proxy(function f(a, b) {}, {});
function fn(n) { let s = ''; for (let i = 0; i < n; i++) s = pf.name + pf.length + typeof pf.call; return s; }
o.push(fn(5));
// handler changes: trap added after reads, trap removed, trap on handler's prototype, getter trap
const h = {}; const p2 = new Proxy({ a: 1 }, h);
function chg(n) { const out = []; for (let i = 0; i < n; i++) { out.push(p2.a); if (i === 1) h.get = () => 'trap'; if (i === 2) delete h.get; if (i === 3) Object.setPrototypeOf(h, { get: () => 'proto' }); if (i === 4) Object.setPrototypeOf(h, null); } return out.join(); }
o.push(chg(7));
// revoked
const rv = Proxy.revocable({ a: 1 }, {});
function rev(n) { let r = ''; try { for (let i = 0; i < n; i++) { r += rv.proxy.a; if (i === 2) rv.revoke(); } } catch (e) { r += e.constructor.name; } return r; }
o.push(rev(6));
// getter throws, setter-only accessor, non-callable proxies, symbols
const t3 = { get boom() { throw new RangeError('b'); }, set only(v) {} };
const p3 = new Proxy(t3, {});
function thr(n) { try { for (let i = 0; i < n; i++) p3.boom; } catch (e) { return e.constructor.name; } }
function setonly(n) { let s; for (let i = 0; i < n; i++) s = p3.only; return String(s); }
o.push(thr(4), setonly(4));
// typeof / method calls through the proxy: this is the proxy
const t4 = { v: 3, m() { return this === p4; }, n() { return this.v; } };
const p4 = new Proxy(t4, {});
function meth(n) { let r; for (let i = 0; i < n; i++) r = [p4.m(), p4.n()].join(); return r; }
o.push(meth(5));
// generator and async readers
function* gen() { for (let i = 0; i < 3; i++) yield p1.a + i; }
o.push([...gen()].join());
// prototype chain: object inheriting from a trapless proxy; receiver is the child
const child = Object.create(p1);
function viaChild(n) { let r; for (let i = 0; i < n; i++) r = child.g + child.a; return r; }
o.push(viaChild(5));
// stack depth and deep nesting
let deep = { v: 1 }; for (let i = 0; i < 50; i++) deep = new Proxy(deep, {});
function dp(n) { let s = 0; for (let i = 0; i < n; i++) s += deep.v; return s; }
o.push(dp(5));
print(o.join('|'));
// expect: 1,str,inh,,proxy,5,|1,str,inh,,other,5,|200|50|f2function|1,1,trap,1,proto,1,1|111TypeError|RangeError|undefined|true,3|1,2,3|other1|5
