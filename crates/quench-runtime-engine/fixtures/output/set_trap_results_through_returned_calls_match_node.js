// forms: Specialized

const o = [];
function no() { return false; }
function yes(t, k, v) { t[k] = v; return true; }
function deeper(x) { return no(x); }
const pChainFalse = new Proxy({}, { set(t, k, v, r) { return no(); } });
const pChainTrue = new Proxy({}, { set(t, k, v, r) { return yes(t, k, v); } });
const pChain2 = new Proxy({}, { set(t, k, v, r) { return deeper(v); } });
const pNative = new Proxy({}, { set(t, k, v, r) { return Reflect.set(t, k, v, r); } });
const pNativeFalse = new Proxy(Object.freeze({ z: 1 }), { set(t, k, v, r) { return Reflect.set(t, k, v, r); } });
const pTernary = new Proxy({}, { set(t, k, v) { return v % 2 === 0 ? yes(t, k, v) : no(); } });
function run(p, n) { 'use strict'; const r = []; for (let i = 0; i < n; i++) { try { p.q = i; r.push('ok'); } catch (e) { r.push(e.constructor.name + ':' + e.message.replace(/ for property.*/, '')); } } return r.join(); }
function sloppy(p, n) { const r = []; for (let i = 0; i < n; i++) r.push(p.q = i); return r.join(); }
for (const p of [pChainFalse, pChainTrue, pChain2, pNative, pTernary]) o.push(run(p, 4), sloppy(p, 3));
function nf(n) { 'use strict'; const r = []; for (let i = 0; i < n; i++) { try { pNativeFalse.z = i; r.push('ok'); } catch (e) { r.push(e.constructor.name); } } return r.join(); }
o.push(nf(3));
// property name in the message
const pm = new Proxy({}, { set() { return false; } });
function msg(n) { 'use strict'; let m; for (let i = 0; i < n; i++) { try { pm.someName = i; } catch (e) { m = e.message; } } return m; }
o.push(msg(3));
function thisField() { 'use strict'; const r = []; for (let i = 0; i < 3; i++) { try { pm.x = 1; } catch (e) { r.push('E'); } } return r.join(); }
o.push(thisField());
print(o.join('|'));
// expect: TypeError:'set' on proxy: trap returned falsish,TypeError:'set' on proxy: trap returned falsish,TypeError:'set' on proxy: trap returned falsish,TypeError:'set' on proxy: trap returned falsish|0,1,2|ok,ok,ok,ok|0,1,2|TypeError:'set' on proxy: trap returned falsish,TypeError:'set' on proxy: trap returned falsish,TypeError:'set' on proxy: trap returned falsish,TypeError:'set' on proxy: trap returned falsish|0,1,2|ok,ok,ok,ok|0,1,2|ok,TypeError:'set' on proxy: trap returned falsish,ok,TypeError:'set' on proxy: trap returned falsish|0,1,2|TypeError,TypeError,TypeError|'set' on proxy: trap returned falsish for property 'someName'|E,E,E
