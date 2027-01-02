class C { #value = 17; read() { return this.#value; } }
const all = []; for (let i = 0; i < 20000; i++) all.push(new C());
console.log(all[19999].read());
