// forms: Specialized

      var out = [];
      function max2(x, y) { return Math.max(x, y); }
      function min2(x, y) { return Math.min(x, y); }
      function max0() { return Math.max(); }
      function max3(x, y, z) { return Math.max(x, y, z); }
      function floor1(x) { return Math.floor(x); }
      function pow2(x, y) { return Math.pow(x, y); }
      function show(v) { return Object.is(v, -0) ? "-0" : String(v); }
      var s = 0, i;
      for (i = 0; i < 300; i++) s += max2(i & 7, 3) + min2(i & 7, 3) + floor1(i / 3) + pow2(i & 3, 2);
      out.push(s);
      var values = [NaN, -0, 0, 1.5, -Infinity, Infinity, 2147483647, -2147483648, "7", null, undefined, true];
      for (i = 0; i < values.length; i++) {
        for (var j = 0; j < values.length; j++) {
          out.push(show(max2(values[i], values[j])) + "/" + show(min2(values[i], values[j])));
        }
        out.push(show(floor1(values[i])), show(pow2(values[i], 0.5)));
      }
      out.push(show(max0()), show(Math.min()), show(max3(1, NaN, 3)), show(max3(-0, 0, -0)));
      // valueOf runs once per argument, in order, even after a NaN.
      var log = [];
      var a = { valueOf: function () { log.push("a"); return 5; } };
      var b = { valueOf: function () { log.push("b"); return NaN; } };
      var c = { valueOf: function () { log.push("c"); return 9; } };
      for (i = 0; i < 3; i++) out.push(show(max3(a, b, c)), show(max2(c, a)), show(min2(a, 4)));
      out.push(log.join(""));
      // A Symbol throws; a BigInt throws.
      try { max2(1, Symbol()); } catch (e) { out.push(e.constructor.name); }
      try { max2(1n, 2); } catch (e) { out.push(e.constructor.name); }
      // Redefined Math.max, then a different native and a user function at the same site.
      var savedMax = Math.max;
      Math.max = function (x, y) { return "mine" + x + y; };
      out.push(max2(1, 2));
      Math.max = Math.min;
      out.push(max2(1, 2));
      Math.max = savedMax;
      out.push(max2(1, 2));
      var M = Math;
      globalThis.Math = { max: function () { return "shadow"; }, min: M.min, floor: M.floor, pow: M.pow };
      out.push(max2(1, 2));
      globalThis.Math = M;
      out.push(max2(1, 2));
      print(out.join("|"));
    
// expect: 17842|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN|NaN|NaN/NaN|-0/-0|0/-0|1.5/-0|-0/-Infinity|Infinity/-0|2147483647/-0|-0/-2147483648|7/-0|0/-0|NaN/NaN|1/-0|-0|0|NaN/NaN|0/-0|0/0|1.5/0|0/-Infinity|Infinity/0|2147483647/0|0/-2147483648|7/0|0/0|NaN/NaN|1/0|0|0|NaN/NaN|1.5/-0|1.5/0|1.5/1.5|1.5/-Infinity|Infinity/1.5|2147483647/1.5|1.5/-2147483648|7/1.5|1.5/0|NaN/NaN|1.5/1|1|1.224744871391589|NaN/NaN|-0/-Infinity|0/-Infinity|1.5/-Infinity|-Infinity/-Infinity|Infinity/-Infinity|2147483647/-Infinity|-2147483648/-Infinity|7/-Infinity|0/-Infinity|NaN/NaN|1/-Infinity|-Infinity|Infinity|NaN/NaN|Infinity/-0|Infinity/0|Infinity/1.5|Infinity/-Infinity|Infinity/Infinity|Infinity/2147483647|Infinity/-2147483648|Infinity/7|Infinity/0|NaN/NaN|Infinity/1|Infinity|Infinity|NaN/NaN|2147483647/-0|2147483647/0|2147483647/1.5|2147483647/-Infinity|Infinity/2147483647|2147483647/2147483647|2147483647/-2147483648|2147483647/7|2147483647/0|NaN/NaN|2147483647/1|2147483647|46340.950001051984|NaN/NaN|-0/-2147483648|0/-2147483648|1.5/-2147483648|-2147483648/-Infinity|Infinity/-2147483648|2147483647/-2147483648|-2147483648/-2147483648|7/-2147483648|0/-2147483648|NaN/NaN|1/-2147483648|-2147483648|NaN|NaN/NaN|7/-0|7/0|7/1.5|7/-Infinity|Infinity/7|2147483647/7|7/-2147483648|7/7|7/0|NaN/NaN|7/1|7|2.6457513110645907|NaN/NaN|0/-0|0/0|1.5/0|0/-Infinity|Infinity/0|2147483647/0|0/-2147483648|7/0|0/0|NaN/NaN|1/0|0|0|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN/NaN|NaN|NaN|NaN/NaN|1/-0|1/0|1.5/1|1/-Infinity|Infinity/1|2147483647/1|1/-2147483648|7/1|1/0|NaN/NaN|1/1|1|1|-Infinity|Infinity|NaN|0|NaN|9|4|NaN|9|4|NaN|9|4|abccaaabccaaabccaa|TypeError|TypeError|mine12|1|2|shadow|2
