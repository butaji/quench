// forms: Specialized
// A lane call passing more values than its callee's parameters keeps them for a sloppy
// callee, whose `f.arguments` and caller's `arguments` read them, and passes a strict
// function, an arrow or a method its parameters alone (`drops_extra_arguments`).

      function sloppy(a) { return sloppy.arguments.length + ":" + Array.prototype.join.call(sloppy.arguments, ","); }
      function viaCaller(a) { return inner(); }
      function inner() { return Array.prototype.join.call(inner.caller.arguments, ","); }
      function strict(a, b) { "use strict"; return a + b; }
      const arrow = (a) => a * 2;
      const object = { method(a) { return a + 1; } };
      function run() {
        let out = "";
        let sum = 0;
        for (let i = 0; i < 2000; i++) {
          out = sloppy(i, 2, 3) + "|" + viaCaller(i, 5, 6);
          sum += strict(i, 1, 2, 3) + arrow(i, 9, 9) + object.method(i, 8);
        }
        return out + "|" + sum;
      }
      print(run());
    
// expect: 3:1999,2,3|1999,5,6|8000000
