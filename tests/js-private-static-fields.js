class C { static #secret = 4; static public = 2; static read() { return this.#secret; } static write(v) { this.#secret = v; } }
console.log(C.read()); C.write(9); console.log(C.read());
C['#value'] = 99; console.log(C.read(), C['#value']);
class D extends C {}
try { D.read(); } catch (e) { console.log(e instanceof TypeError); }
console.log(Object.keys(C).join(',')); console.log(Object.getOwnPropertyNames(C).includes('#secret'));
const copy = Object.assign({}, C); console.log(Object.keys(copy).join(','));
class O { #x = 5; read(o) { return o?.#x; } }
const o = new O(); console.log(o.read(o)); console.log(o.read(null));
