// Typed functions, arrows and methods that keep running are compiled while they run, like those of plain JavaScript.
interface Fib { (n: number): number }
class Base { step(n: number): number { return n; } }
class Fibs extends Base {
  #last: number = 0;
  constructor(private readonly low: number) { super(); }
  plain(n: number): number { return n < this.low ? super.step(n) : this.plain(n - 1) + this.plain(n - 2); }
  static fixed(n: number): number { return n < 2 ? n : Fibs.fixed(n - 1) + Fibs.fixed(n - 2); }
  #own(n: number): number { this.#last = n; return n < 2 ? n : this.#own(n - 1) + this.#own(n - 2); }
  own(n: number): number { return this.#own(n); }
}
const fibs = new Fibs(2);
function typed(n: number): number { return n < 2 ? n : typed(n - 1) + typed(n - 2); }
const arrow = (n: number): number => (n < 2 ? n : arrow(n - 1) + arrow(n - 2));
const literal = { go<T extends number>(n: T): number { return n < 2 ? n : literal.go(n - 1) + literal.go(n - 2); } };
const every: Record<string, Fib> = { typed, arrow, method: (n) => fibs.plain(n), fixed: Fibs.fixed, own: (n) => fibs.own(n), literal: (n) => literal.go(n) };

for (const [name, fib] of Object.entries(every)) {
  const round = (): number => {
    const start = Date.now();
    if (fib(24) !== 46368) throw new Error(name + ": a wrong answer");
    return Date.now() - start;
  };
  const first = Math.max(round(), round());
  let rounds = 0;
  while (round() * 2 > first) if (++rounds === 400) throw new Error(name + ": nothing was compiled");
}

function lost(n: number): number | null { return n % 2 === 0 ? null : n; }
for (let i = 0; i < 200000; i++) if ((lost(i) === null) !== (i % 2 === 0)) throw new Error("null is not the same null in compiled code");
function same<T>(x: T): T { return x; }
function sum(n: number): number { let s: number = 0; for (let i: number = 0; i < n; i++) { s += same<number>(i); } return s; }
let total = 0; for (let k = 0; k < 30000; k++) total += sum(10);
if (total !== 1350000) throw new Error("wrong sum " + total);
console.log("ts hot function ok");
