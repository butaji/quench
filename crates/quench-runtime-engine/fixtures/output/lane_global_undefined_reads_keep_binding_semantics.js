// forms: Specialized
// A static global read of `undefined` answers its value in the lane, while a direct
// eval's `var undefined` and a `with` object's property still shadow it, and neither an
// eval's own `let` nor a write to the global changes it.

      const out = [];
      function f() { eval("var undefined = 1"); let s; for (let i = 0; i < 3; i++) s = undefined; return s; }
      function g(o) { with (o) { let s; for (let i = 0; i < 3; i++) s = undefined; return s; } }
      function h() { let s = 0; for (let i = 0; i < 1000; i++) s = typeof undefined + (undefined === void 0); return s; }
      out.push(f(), g({ undefined: "w" }), g({}), h());
      (0, eval)("let undefined = 3");
      globalThis.undefined = 7; out.push(h());
      print(out.join(" "));
    
// expect: 1 w  undefinedtrue undefinedtrue
