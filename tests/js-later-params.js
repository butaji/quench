// A long function whose parameters use its class: its body may wait, its parameters are read with the class.
class A {
  #o = { x: 7 };
  constructor(f) { this.f = f; }
  async #g(m, r = this.#o.x) {
    const parts = ['one', 'two', 'three', 'four', 'five', 'six'].map((s) => s.length);
    let sum = 0; for (const p of parts) sum += p; while (sum > 100) sum -= 1;
    return r + m + sum;
  }
  plain(m, r = this.#o.x) {
    const parts = ['one', 'two', 'three', 'four', 'five', 'six'].map((s) => s.length);
    let sum = 0; for (const p of parts) sum += p; while (sum > 100) sum -= 1;
    return r + m + sum;
  }
  run() { return this.#g(1); }
}
if (new A().plain(1) !== 30) throw new Error('plain ' + new A().plain(1));
new A().run().then((n) => console.log(n === 30 ? 'later params ok' : 'later params wrong ' + n));
