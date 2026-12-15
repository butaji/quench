// forms: Specialized
// An inherited read's record keeps the entry that last answered it as its hint, and the
// entry its answer while no prototype changes (`bake_hint_answer`):
// instances of sibling and nested subclasses reading one site, a method replaced on the
// base prototype, shadowed on an intermediate one and deleted again, and a receiver moved
// to another prototype each read the method the receiver in hand inherits. Expected value
// is Node's (v26).

      class A { m() { return 1; } }
      class B extends A {}
      class C extends B { constructor() { super(); this.c = 1; } }
      class D extends B { constructor() { super(); this.d = 1; this.e = 2; } }
      class E extends C {}
      var c = new C(), d = new D(), e = new E();
      function read(o) { var f = o.m; return f.call(o); }
      var s = 0, i;
      for (i = 0; i < 300; i++) s += read(c);
      for (i = 0; i < 300; i++) s += read(i & 1 ? c : d);
      for (i = 0; i < 300; i++) s += read(i % 3 === 0 ? e : i % 3 === 1 ? d : c);
      A.prototype.m = function () { return 10; };
      for (i = 0; i < 300; i++) s += read(i & 1 ? c : d);
      B.prototype.m = function () { return 100; };
      for (i = 0; i < 300; i++) s += read(i & 1 ? e : d);
      delete B.prototype.m;
      for (i = 0; i < 300; i++) s += read(i & 1 ? c : e);
      var moved = new C();
      Object.setPrototypeOf(moved, { m() { return 1000; } });
      for (i = 0; i < 300; i++) s += read(i & 1 ? moved : c);
      A.prototype.m = function () { return 7; };
      for (i = 0; i < 300; i++) s += read(i % 3 === 0 ? e : i % 3 === 1 ? d : c);
      print(String(s));
    
// expect: 190500
