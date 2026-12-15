// forms: Specialized
// A hot function builds objects through a forwarding constructor whose initializer calls
// a function and returns an object: the construction yields the receiver whatever the
// initializer returns, and a prototype change after the bodies are hot takes the next
// construction off the native path.

      var Class = { create: function () { return function () { this.initialize.apply(this, arguments); }; } };
      var C = Class.create();
      function scale(v) { return v * 3; }
      C.prototype = { initialize: function (x, y) { this.x = scale(x); this.y = y + 1; return { x: -1 }; } };
      function make(i) { return new C(i, 2); }
      function run(n) { var s = 0; for (var i = 0; i < n; i++) { var c = make(i); s += c.x + c.y; } return s; }
      var out = [];
      for (var k = 0; k < 60; k++) { run(300); }
      out.push(run(10));
      C.prototype.initialize = function (x, y) { this.x = x; this.y = 0; };
      out.push(run(10));
      print(out.join());
    
// expect: 165,45
