class Base { #x = 2; read() { return this.#x; } }
class Child extends Base { #x = 8; own() { return this.#x; } }
const child = new Child(); console.log(child.read(), child.own());
function make() { return class { #y = 1; read() { return this.#y; } }; }
const A = make(), B = make(); try { A.prototype.read.call(new B()); } catch (e) { console.log('brand'); }
try { Base.prototype.read.call({}); } catch (e) { console.log('own-brand'); }
try { A.prototype.read.call({}); } catch (e) { console.log(e instanceof TypeError); }
