// forms: Specialized

const o = [];
const log = [];
const base = { set inh(v) { log.push('setter:' + (this === p1) + ':' + v); }, ro: 1 };
Object.defineProperty(base, 'ro2', { value: 1, writable: false, configurable: true });
const t1 = Object.create(base); t1.a = 1;
Object.defineProperty(t1, 'ro', { value: 5, writable: false, configurable: true });
const p1 = new Proxy(t1, {});
function w(p, n) { 'use strict'; let last; for (let i = 0; i < n; i++) { last = (p.a = i); p.fresh = i; } return last; }
o.push(w(p1, 5), JSON.stringify(t1), Object.keys(t1).join());
function setter(p, n) { 'use strict'; for (let i = 0; i < n; i++) p.inh = i; return log.length + ':' + log[0]; }
o.push(setter(p1, 3));
function ro(p, n) { 'use strict'; const r = []; for (let i = 0; i < n; i++) { try { p.ro = i; r.push('w'); } catch (e) { r.push(e.constructor.name); } try { p.ro2 = i; r.push('w'); } catch (e) { r.push(e.constructor.name); } } return r.join(); }
o.push(ro(p1, 2));
function sloppyRo(p, n) { let r = 0; for (let i = 0; i < n; i++) { p.ro = i; r += (p.ro === 5 ? 1 : 0); } return r; }
o.push(sloppyRo(p1, 3));
// nested trapless; frozen / sealed / non-extensible
const nest = new Proxy(new Proxy({ x: 0 }, {}), {});
function nn(n) { 'use strict'; for (let i = 0; i < n; i++) nest.x = i; return nest.x; }
o.push(nn(5));
const fz = new Proxy(Object.freeze({ x: 1 }), {}); const ne = new Proxy(Object.preventExtensions({ x: 1 }), {}); const se = new Proxy(Object.seal({ x: 1 }), {});
function fr(p, n) { 'use strict'; const r = []; for (let i = 0; i < n; i++) { try { p.x = i + 10; r.push('x'); } catch (e) { r.push('E'); } try { p.y = i; r.push('y'); } catch (e) { r.push('E'); } } return r.join(''); }
o.push(fr(fz, 2), fr(ne, 2), fr(se, 2));
// handler has defineProperty / gopd traps, set trap undefined, handlers changing
const dlog = [];
const pd = new Proxy({ a: 1 }, { defineProperty(t, k, d) { dlog.push('d:' + k); return Reflect.defineProperty(t, k, d); } });
const pg = new Proxy({ a: 1 }, { getOwnPropertyDescriptor(t, k) { dlog.push('g:' + k); return Reflect.getOwnPropertyDescriptor(t, k); } });
function viaTraps(p, n) { 'use strict'; for (let i = 0; i < n; i++) p.a = i; return p.a; }
o.push(viaTraps(pd, 3), viaTraps(pg, 3), dlog.join());
const h = {}; const ph = new Proxy({ a: 0 }, h);
function chg(n) { 'use strict'; const r = []; for (let i = 0; i < n; i++) { ph.a = i; r.push(ph.a); if (i === 1) h.set = (t, k, v) => { t[k] = v * 100; return true; }; if (i === 2) delete h.set; if (i === 3) h.set = undefined; if (i === 4) h.defineProperty = (t, k, d) => Reflect.defineProperty(t, k, { ...d, value: -1 }); } return r.join(); }
o.push(chg(7));
// receiver is a child of the proxy; array, function targets; symbols; numeric keys
const child = Object.create(p1);
function viaChild(n) { 'use strict'; for (let i = 0; i < n; i++) child.a = i; return Object.keys(child).join() + ':' + t1.a; }
o.push(viaChild(4));
const pa = new Proxy([1, 2], {});
function arr(n) { 'use strict'; for (let i = 0; i < n; i++) { pa[i] = i * 2; pa.length = n; } return JSON.stringify(pa); }
o.push(arr(4));
const pfn = new Proxy(function () {}, {});
function fn(n) { 'use strict'; for (let i = 0; i < n; i++) pfn.tag = i; return pfn.tag; }
o.push(fn(3));
const rv = Proxy.revocable({}, {});
function rev(n) { 'use strict'; let r = ''; try { for (let i = 0; i < n; i++) { rv.proxy.a = i; r += i; if (i === 2) rv.revoke(); } } catch (e) { r += e.constructor.name; } return r; }
o.push(rev(6));
// setting a function value invalidates method caches
const t5 = { m() { return 1; } }; const p5 = new Proxy(t5, {});
function meth(n) { 'use strict'; let s = 0; for (let i = 0; i < n; i++) { s += t5.m(); if (i === 2) p5.m = () => 10; } return s; }
o.push(meth(6));
print(o.join('|'));
// expect: 4|{"a":4,"fresh":4}|a,fresh|3:setter:true:0|TypeError,TypeError,TypeError,TypeError|3|4|EEEE|xExE|xExE|2|2|d:a,d:a,d:a,g:a,g:a,g:a|0,1,200,3,4,-1,-1|a:4|[0,2,4,6]|2|012TypeError|33
