// forms: Specialized
// A frameless activation that calls a native becomes a VM frame, in which the lane goes
// on: the general steps it then runs in place (computed keys, spreads, object literals)
// read and write that frame's registers, not its caller's.

      function ensure(obj, tag) {
        for (var i = 0, keys = Object.keys(obj); i < keys.length; i++) {
          var key = keys[i];
          var fns = obj[key];
          if (typeof fns === 'function') obj[key] = { enter: fns, [tag + i]: [i, ...keys] };
        }
        return obj;
      }
      function visit(n) {
        var out = [], a = 'a', b = 1.5, c = null;
        for (var j = 0; j < n; j++) {
          var visitor = ensure({ x() {}, y: { enter: j } }, 'k');
          out.push(typeof visitor.x.enter + visitor.x.k0.join('|') + visitor.y.enter + a + b + c);
        }
        return out.join(',');
      }
      print(visit(3));
    
// expect: function0|x|y0a1.5null,function0|x|y1a1.5null,function0|x|y2a1.5null
