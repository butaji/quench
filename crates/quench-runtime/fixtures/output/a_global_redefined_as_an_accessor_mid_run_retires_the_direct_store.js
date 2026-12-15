// forms: Modes
      globalThis.target = 0;
      var hits = 0;
      function writer(n) { for (var i = 0; i < n; i++) target = i; return target; }
      for (var round = 0; round < 300; round++) writer(100);
      print(writer(100));
      Object.defineProperty(globalThis, "target", { set(value) { hits += 1; }, get() { return 7; }, configurable: true });
      print(writer(100));
      print(hits);
      Object.defineProperty(globalThis, "target", { value: 0, writable: true, enumerable: true, configurable: true });
      print(writer(100));
      Object.defineProperty(globalThis, "target", { writable: false });
      print(writer(100));
      delete globalThis.target;
      print(typeof target);
      print((function () { "use strict"; try { target = 1; } catch (error) { return error.constructor.name; } return "none"; })());
// expect: 99
// expect: 7
// expect: 100
// expect: 99
// expect: 99
// expect: undefined
// expect: ReferenceError
