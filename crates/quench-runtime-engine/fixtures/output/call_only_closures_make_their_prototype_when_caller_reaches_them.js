// forms: Specialized

      var seen = [];
      function probe() {
        var f = probe.caller;
        var d = Object.getOwnPropertyDescriptor(f, 'prototype');
        var names = Object.getOwnPropertyNames(f).filter(function (n) { return n !== 'arguments' && n !== 'caller'; });
        seen.push([names.join(','), typeof d.value, d.writable, d.enumerable, d.configurable,
          f.prototype.constructor === f, Object.getOwnPropertyNames(f.prototype).join(','),
          Object.getPrototypeOf(f.prototype) === Object.prototype].join('|'));
        var o = new f(true);
        seen.push(o instanceof f);
        return 1;
      }
      function callOnly(n) {
        var loop;
        var total = 0;
        loop = function (stop) { if (stop) return 0; total += n; return probe(); };
        (loop(false)), (total += 1);
        return total;
      }
      function escapes() {
        var g;
        g = function () { return 1; };
        var k;
        k = function () { return arguments.callee === k; };
        var e;
        e = function () { return 4; };
        e();
        return [typeof g.prototype, k(), eval('typeof e.prototype')].join('|');
      }
      function returned() { var r; r = function () { return 3; }; return r; }
      print(JSON.stringify([callOnly(5), escapes(), typeof returned().prototype, seen]));
    
// expect: [6,"object|true|object","object",["length,name,prototype|object|true|false|false|true|constructor|true",true]]
