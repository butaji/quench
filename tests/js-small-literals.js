// A small literal made in compiled code is an object with its own fields, also when every field is a constant, and a constructor that returns one gives it back.
class One { constructor(n) { this.n = n + 1; if (n === 7) return { n: 7 } } }
class Two { constructor(n) { this.n = n + 1; if (n === 7) return { n: 7, m: 1 } } }
class Three { constructor(n) { this.n = n + 1; if (n === 7) return { n: 7, m: 1, k: 'k' } } }
class Four { constructor(n) { this.n = n + 1; if (n === 7) return { n: 7, m: 1, k: 'k', l: null } } }
class Held { constructor(n) { this.n = n + 1; if (n === 7) { const r = { n: 7 }; return r } } }
function Plain(n) { this.n = n + 1; if (n === 7) return { n: 7 } }
function either(n) { return n === 7 ? { n: 7 } : { n: n + 1 } }
const constant = () => ({ a: 1, b: 'b' });
const ways = [i => new One(i), i => new Two(i), i => new Three(i), i => new Four(i), i => new Held(i), i => new Plain(i), either];
function sum(way) {
  let s = 0;
  for (let i = 0; i < 20000; i++) s += way(i % 8).n;
  return s;
}
function same() {
  let last = null, bad = 0;
  for (let i = 0; i < 20000; i++) {
    const o = constant();
    if (typeof o !== 'object' || o === last || o.a !== 1 || o.b !== 'b') bad++;
    o.a = 2;
    last = o;
  }
  return bad;
}
const got = ways.map(sum), want = 2500 * (1 + 2 + 3 + 4 + 5 + 6 + 7 + 7);
got.forEach((s, i) => { if (s !== want) throw new Error(`way ${i} adds up to ${s}, not ${want}`) });
if (same() !== 0) throw new Error('a constant literal is not a new object each time');
console.log('js small literals ok');
