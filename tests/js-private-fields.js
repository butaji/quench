class C { #value = 41; read() { return this.#value; } write(v) { this.#value = v; } }
const c = new C(); console.log(c.read()); c.write(42); console.log(c.read());
c['#value'] = 99; console.log(c.read(), c['#value']);
let names = ''; for (const k in c) names += k + ','; console.log(names);
const copy = { ...c }; let copied = ''; for (const k in copy) copied += k + ','; console.log(copied);
