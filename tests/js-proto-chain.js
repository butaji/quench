let out = [];
function A() {} function B() {} function C() {}
B.prototype = Object.create(A.prototype); C.prototype = Object.create(B.prototype);
A.prototype.f = function () { return "a"; };
function get(o) { return o.f && o.f(); }
let c = new C(); c.x = 1;
out.push(get(c), get(c));
B.prototype.f = function () { return "b"; }; out.push(get(c), get(c));
C.prototype.f = function () { return "c"; }; out.push(get(c));
delete C.prototype.f; out.push(get(c), get(c));
delete B.prototype.f; out.push(get(c), get(c));
A.prototype.f = function () { return "a2"; }; out.push(get(c));
Object.defineProperty(B.prototype, "f", { get() { return () => "getter"; }, configurable: true }); out.push(get(c), get(c));
Object.defineProperty(B.prototype, "f", { value: () => "value", configurable: true, writable: true }); out.push(get(c), get(c));
Object.setPrototypeOf(B.prototype, { f() { return "other"; } }); delete B.prototype.f; out.push(get(c), get(c));
Object.setPrototypeOf(B.prototype, null); out.push(String(get(c)));
Object.setPrototypeOf(c, A.prototype); out.push(get(c), get(c));
function P(v) { this.a = v; this.b = v + 1; }
let seen = [];
new P(1); new P(2); out.push(JSON.stringify(new P(3)));
Object.defineProperty(P.prototype, "b", { set(v) { seen.push(v); }, configurable: true });
let p = new P(4); out.push(JSON.stringify(p), seen.join());
delete P.prototype.b; new P(5); out.push(JSON.stringify(new P(6)));
Object.defineProperty(Object.prototype, "b", { value: 0, writable: false, configurable: true });
out.push(JSON.stringify(new P(7))); delete Object.prototype.b; out.push(JSON.stringify(new P(8)));
function add(o, v) { o.z = v; return o; }
let q = {}; add(q, 1); add({}, 1);
let frozen = Object.preventExtensions({}); add(frozen, 2); out.push(String(frozen.z));
let base = {}; let kid = Object.create(base);
function z(o) { return o.z; } out.push(String(z(kid)), String(z(kid))); add(base, 5); out.push(z(kid)); base.z = 6; out.push(z(kid));
let map = Object.create({ hit: 1 }); for (let i = 0; i < 100; i++) map["k" + i] = i;
function hit(o) { return o.hit; } out.push(hit(map), hit(map)); map.hit = 2; out.push(hit(map)); delete map.hit; out.push(hit(map));
let arr = [1]; function push(a) { return a.push(1); } push(arr); push(arr); arr.push = () => "own"; out.push(push(arr)); delete arr.push; out.push(push(arr));
const want = 'a,a,b,b,c,b,b,a,a,a2,getter,getter,value,value,other,other,undefined,a2,a2,{"a":3,"b":4},{"a":4},5,{"a":6,"b":7},{"a":7},{"a":8,"b":9},undefined,undefined,undefined,5,6,1,1,2,1,own,4';
if (out.join() !== want) throw new Error(out.join());
console.log("js proto chain ok");
