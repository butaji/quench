// forms: Specialized
// Private fields, brand checks and class field definitions run in place; Proxy and
// frozen receivers, double initialization and named field functions stay exact.

      const out = [];
      class Base { constructor(o) { if (o) return o; } }
      class Stamp extends Base { #s = 1; static has(o) { return #s in o; } static get(o) { return o.#s; } }
      class P { #a = 1; #b; #m() { return this.#a; } constructor(x) { this.#b = x; } read() { return [this.#a, this.#b, this.#m()].join(":"); } static isP(o) { try { o.#a; return true; } catch (e) { return e.constructor.name; } } }
      for (let i = 0; i < 3; i++) {
        out.push(new P(i).read(), P.isP(new P(1)), P.isP({}));
        const target = {}; new Stamp(target); out.push(Stamp.has(target), Stamp.get(target));
        try { new Stamp(target); } catch (e) { out.push(e.constructor.name); }
        const proxy = new Proxy({}, {}); new Stamp(proxy); out.push(Stamp.has(proxy));
        class F extends Base { x = 1; y = 2; }
        const frozen = Object.freeze({}); try { new F(frozen); } catch (e) { out.push(e.constructor.name); }
        const seen = []; const prox = new Proxy({}, { defineProperty(t, k, d) { seen.push(k); return Reflect.defineProperty(t, k, d); } });
        new F(prox); out.push(seen.join("+"), Object.keys(new F()).join());
        class N { f = function () {}; g = () => {}; ["h"] = class {}; } const n = new N(); out.push(n.f.name, n.g.name, n.h.name);
      }
      print(out.join("|"));
    
// expect: 1:0:1|true|TypeError|true|1|TypeError|true|TypeError|x+y|x,y|f|g|h|1:1:1|true|TypeError|true|1|TypeError|true|TypeError|x+y|x,y|f|g|h|1:2:1|true|TypeError|true|1|TypeError|true|TypeError|x+y|x,y|f|g|h
