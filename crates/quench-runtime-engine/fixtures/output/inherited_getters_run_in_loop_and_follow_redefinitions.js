// forms: Specialized

const k = Symbol('k');
const out = [];
function read(o) { let r; for (let i = 0; i < 4; i++) r = o.v; return r; }
function readK(o) { let r; for (let i = 0; i < 4; i++) r = o[k]; return r; }
let calls = 0;
class Base { get v() { calls++; return 'base:' + this.tag; } get [k]() { calls++; return 'kbase:' + this.tag; } }
class Mid extends Base {}
class Leaf extends Mid { constructor() { super(); this.tag = 'leaf'; } }
const l = new Leaf();
out.push(read(l), readK(l), calls);
// a getter that throws, observed by the caller
class T { get v() { throw new Error('boom'); } get [k]() { throw new Error('kboom'); } }
class T2 extends T {}
const t = new T2();
try { read(t); } catch (e) { out.push(e.message); }
try { readK(t); } catch (e) { out.push(e.message); }
// redefine on the middle of the chain: data shadows the getter
Object.defineProperty(Mid.prototype, 'v', { value: 'mid-data', configurable: true, writable: true });
Mid.prototype[k] = 'kmid-data';
out.push(read(l), readK(l));
delete Mid.prototype.v; delete Mid.prototype[k];
out.push(read(l), readK(l));
// replace the getter itself
Object.defineProperty(Base.prototype, 'v', { get() { return 'new:' + this.tag; }, configurable: true });
Object.defineProperty(Base.prototype, k, { get() { return 'knew:' + this.tag; }, configurable: true });
out.push(read(l), readK(l));
// own data on the receiver shadows
l.v = 'own'; out.push(read(l));
const l2 = new Leaf(); Object.defineProperty(l2, k, { value: 'kown' }); out.push(readK(l2));
// getter returning arguments.length and this identity; native getters
class A { get v() { return [arguments.length, this === a2]; } }
class B extends A {}
const a2 = new B(); out.push(JSON.stringify(read(a2)));
const m = new (class extends Map {})([[1, 2]]); let s; for (let i = 0; i < 4; i++) s = m.size; out.push(s);
// a bound getter and a generator-free async-free getter of another realm-like proto
const bound = Object.create(Object.create({ get v() { return 'plain:' + (this === bound); } }));
out.push(read(bound));
// deep chain (six links)
let proto = { get v() { return 'deep'; } };
for (let i = 0; i < 6; i++) proto = Object.create(proto);
out.push(read(proto));
print(JSON.stringify(out));
// expect: ["base:leaf","kbase:leaf",8,"boom","kboom","mid-data","kbase:leaf","base:leaf","kbase:leaf","new:leaf","knew:leaf","new:leaf","kown","[0,true]",1,"plain:true","deep"]
