// forms: Specialized
// Arrows called as frameless activations read `this` from the environment they
// closed over: call/apply/bind receivers are ignored, a derived constructor's
// arrow throws before `super()` and sees the object after, and strict and
// sloppy outer functions keep their own `this`.

      const out = [];
      const obj = { tag: 'o', m() { const a = () => this.tag; const b = (x) => x + (this ? this.tag : '-'); return [a(), b(1), a.call({ tag: 'X' }), b.apply({ tag: 'Y' }, [2])].join(); } };
      class P { constructor() { this.v = 'p'; } }
      class D extends P { constructor() { const early = () => { try { return this.v; } catch (e) { return e.constructor.name; } }; out.push(early()); super(); const late = () => this.v; out.push(late(), early()); } }
      function sloppyOuter() { const a = () => typeof this; return a(); }
      function strictOuter() { 'use strict'; const a = () => this; return a(); }
      function args() { const a = () => arguments.length; return a(); }
      const top = () => typeof this;
      for (let i = 0; i < 3; i++) {
        out.push(obj.m());
        new D();
        out.push(sloppyOuter(), String(strictOuter()), strictOuter.call(5), args(1, 2, 3), top());
        const bound = (() => this).bind({ z: 1 }); out.push(typeof bound());
        out.push([1, 2, 3].map((x) => x * 2).join(''));
      }
      print(out.join('|'));
    
// expect: o,1o,o,2o|ReferenceError|p|p|object|undefined|5|3|object|object|246|o,1o,o,2o|ReferenceError|p|p|object|undefined|5|3|object|object|246|o,1o,o,2o|ReferenceError|p|p|object|undefined|5|3|object|object|246
