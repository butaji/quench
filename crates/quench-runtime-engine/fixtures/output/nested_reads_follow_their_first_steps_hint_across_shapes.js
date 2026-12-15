// forms: Specialized
// A nested read's record keeps the own entry its first step last hit as its hint
// (`nested_hit_in_lane`): bases of two layouts holding the first field at different
// slots, alternating and in runs, a prototype-held first field, and a parser whose `this`
// gains a field mid-run each read the field the layout in hand holds. Expected value is
// Node's (v26).

      function A(t) { this.t = t; }
      function B(t) { this.pad = 0; this.t = t; }
      function C() {}
      C.prototype.t = { label: 5 };
      var leafA = { label: 7 }, leafB = { label: 9 };
      function read(o) { return o.t.label; }
      function Parser(late) { this.type = leafA; this.pos = 0; if (late) this.inTemplate = true; }
      Parser.prototype.label = function () { return this.type.label; };
      var s = 0, i;
      for (i = 0; i < 300; i++) s += read(new A(leafA));
      for (i = 0; i < 300; i++) s += read(new B(leafB));
      for (i = 0; i < 300; i++) s += read(i & 1 ? new A(leafA) : new B(leafB));
      for (i = 0; i < 300; i++) s += read(i % 3 ? new C() : new A(leafB));
      var early = new Parser(false), late = new Parser(true);
      for (i = 0; i < 600; i++) s += (i < 200 || i > 400 ? early : late).label();
      late.type = leafB;
      for (i = 0; i < 300; i++) s += late.label() + early.label();
      print(String(s));
    
// expect: 18100
