// forms: Specialized

      const out = [];
      const tag = "outer";
      class Base { hello() { return "base-hello"; } }
      class A extends Base {
        get = () => this.v;
        shadow = () => tag;
        nt = () => typeof new.target;
        ev = () => eval("typeof tag");
        sup = () => super.hello();
        fn = function () { return this === undefined ? "u" : typeof this; };
        named = () => 1;
        constructor(v) { super(); this.v = v; }
      }
      class B {
        shadow = () => tag;
        self = () => this;
        constructor(tag) { this.p = tag; }
      }
      class C { inc = () => ++this.n; n = 0; }
      const e = "outer-e", x = "outer-x";
      class M { own = (e, ...rest) => e + rest.length; reads = (y) => x + y; constructor(e, x) { this.e = e; } }
      for (let i = 0; i < 3; i++) {
        const a = new A(i), a2 = new A(i + 10);
        out.push(a.get(), a2.get(), a.shadow(), a.nt(), a.ev(), a.sup(), a.fn(), a.fn.call(5), a.named.name, a.get.name, a.get !== a2.get);
        const b = new B("ctor-param");
        out.push(b.shadow(), b.self() === b, b.p, Object.keys(b).join());
        const c = new C(); c.inc(); out.push(c.inc(), c.n);
        const m = new M("ctor-e", "ctor-x"); out.push(m.own("arg", 1, 2), m.reads("!"), m.e);
      }
      print(out.join("|"));
    
// expect: 0|10|outer|undefined|string|base-hello|object|number|named|get|true|outer|true|ctor-param|shadow,self,p|2|2|arg2|outer-x!|ctor-e|1|11|outer|undefined|string|base-hello|object|number|named|get|true|outer|true|ctor-param|shadow,self,p|2|2|arg2|outer-x!|ctor-e|2|12|outer|undefined|string|base-hello|object|number|named|get|true|outer|true|ctor-param|shadow,self,p|2|2|arg2|outer-x!|ctor-e
