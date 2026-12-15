// forms: Modes
      class Base { constructor(...parts) { this.total = parts.reduce((sum, part) => sum + part, 0); } }
      class Derived extends Base { constructor(first, ...rest) { super(first, ...rest); this.count = rest.length + 1; } }
      function sum() { let total = 0; for (let i = 0; i < arguments.length; i++) total += arguments[i]; return total; }
      function spread(values) { return sum(...values) + new Derived(...values).total; }
      let last = 0;
      for (let repeat = 0; repeat < 400; repeat++) last = spread([repeat, 2, 3]);
      const lazy = { *[Symbol.iterator]() { yield 4; yield 5; } };
      print(last + " " + spread(lazy) + " " + new Derived(1, 2, 3).count);
// expect: 808 18 3
