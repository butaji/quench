// forms: Specialized

const k = Symbol('k'), m = Symbol('m');
const out = [];
function read(o, key) { let r; for (let i = 0; i < 4; i++) r = o[key]; return r; }
// own data, then delete and re-add
const a = { [k]: 1 };
out.push(read(a, k)); delete a[k]; out.push(read(a, k)); a[k] = 2; out.push(read(a, k));
// inherited through two prototypes, then a holder change, a shadow, a delete
const base = { [k]: 'base' }; const mid = Object.create(base); const obj = Object.create(mid);
out.push(read(obj, k)); base[k] = 'base2'; out.push(read(obj, k));
mid[k] = 'mid'; out.push(read(obj, k)); delete mid[k]; out.push(read(obj, k));
// absent, then added on a prototype
const p2 = {}; const o2 = Object.create(p2);
out.push(String(read(o2, m))); p2[m] = 'added'; out.push(read(o2, m));
Object.prototype[m] = 'top'; const o3 = {}; out.push(read(o3, m)); delete Object.prototype[m]; out.push(String(read(o3, m)));
// holder turned accessor
const h = { [k]: 'data' }; const o4 = Object.create(h); out.push(read(o4, k));
let calls = 0; Object.defineProperty(h, k, { get() { calls++; return this === o4 ? 'getter-this' : 'bad'; }, configurable: true });
out.push(read(o4, k), calls);
// receiver's prototype replaced
const pa = { [k]: 'pa' }, pb = { [k]: 'pb' }; const o5 = Object.create(pa); out.push(read(o5, k));
Object.setPrototypeOf(o5, pb); out.push(read(o5, k));
// two receivers of one shape with different prototypes
const q1 = Object.create(pa), q2 = Object.create(pb); out.push(read(q1, k), read(q2, k), read(q1, k));
// own accessor and non-writable own
const o6 = { get [k]() { return 'own-get'; } }; out.push(read(o6, k));
const o7 = {}; Object.defineProperty(o7, k, { value: 'ro', writable: false }); out.push(read(o7, k));
// class instance fields and prototype methods
class C { [k] = 'field'; [m]() { return 'method'; } }
class D extends C {}
const d = new D(); out.push(read(d, k), read(d, m).call(d));
C.prototype[m] = function () { return 'replaced'; }; out.push(read(d, m).call(d));
// symbol on a function, an array and a primitive wrapper
function f() {} f[k] = 'fn'; out.push(read(f, k));
const arr = [1]; arr[k] = 'arr'; out.push(read(arr, k), typeof read(arr, Symbol.iterator));
out.push(typeof read('s', Symbol.iterator), read(Object('s'), Symbol.toStringTag) === undefined);
// Proxy on the chain
const px = new Proxy({}, { get(t, key, r) { return key === k ? 'proxy' : undefined; } });
const o8 = Object.create(px); out.push(read(o8, k));
// many shapes through one site
const many = []; for (let i = 0; i < 40; i++) { const o = { ['x' + i]: i, [k]: i }; many.push(o); }
let sum = 0; for (let j = 0; j < 3; j++) for (const o of many) sum += o[k]; out.push(sum);
// collection in between
const keep = { [k]: 'kept' }; out.push(read(keep, k)); for (let i = 0; i < 200000; i++) ({ i }); out.push(read(keep, k));
print(JSON.stringify(out));
// expect: [1,null,2,"base","base2","mid","base2","undefined","added","top","undefined","data","getter-this",4,"pa","pb","pa","pb","pa","own-get","ro","field","method","replaced","fn","arr","function","function",true,"proxy",2340,"kept","kept"]
