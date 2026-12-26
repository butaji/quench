// A loop whose end is always the same stays when its method is compiled as a whole: what it does to the object counts, not only its answer.
class Reader {
  constructor() { this.at = 0; }
  fail(text) { throw new Error(text); }
  until(end) {
    while (true) {
      if (this.at == 5) break;
      else if (this.at === 77) { while (true) { this.fail(end); } }
      else this.at++;
    }
    return this.at;
  }
}
const reader = new Reader();
const stop = Date.now() + 900;
let rounds = 0;
do {
  for (let k = 0; k < 2000; k++) {
    reader.at = k & 3;
    const got = reader.until("end");
    if (got !== 5) throw new Error("got " + got + ", want 5, in round " + (rounds + k));
  }
  rounds += 2000;
} while (Date.now() < stop);
