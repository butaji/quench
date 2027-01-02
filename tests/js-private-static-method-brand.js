class C {
  static #n = 3;
  static #m() { return 7; }
  static get #g() { return this.#n; }
  static set #g(value) { this.#n = value; }
  static read() { return this.#m() + this.#g; }
  static write(value) { this.#g = value; return this.#g; }
}
class D extends C {}
console.log(C.read(), C.write(9));
try { D.read(); } catch (error) { console.log(error.constructor.name); }
try { D.write(12); } catch (error) { console.log(error.constructor.name); }
