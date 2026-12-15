// forms: Specialized
// `charCodeAt` of a string at an integer index runs in the lane; other receivers and
// indexes, out-of-range positions and a replaced method keep their semantics.

      const out = [];
      function scan(s) { let t = 0; for (let i = -1; i <= s.length; i++) { const c = s.charCodeAt(i); t += Number.isNaN(c) ? 1000 : c; } return t; }
      for (let k = 0; k < 3; k++) {
        out.push(scan("abc"), scan(""), scan("é\u{1F600}"), "abc".charCodeAt(), "abc".charCodeAt(1.7), "abc".charCodeAt("2"), "abc".charCodeAt(NaN));
        out.push(new String("xyz").charCodeAt(1), String.prototype.charCodeAt.call(12, 0), "a".charCodeAt(2 ** 31));
        try { String.prototype.charCodeAt.call(null, 0); } catch (e) { out.push(e.constructor.name); }
        const o = { valueOf() { out.push("vo"); return 1; } }; out.push("abc".charCodeAt(o));
      }
      const saved = String.prototype.charCodeAt;
      String.prototype.charCodeAt = function (i) { return "patched" + i; };
      out.push("abc".charCodeAt(1));
      String.prototype.charCodeAt = saved;
      out.push("abc".charCodeAt(1));
      print(out.join(","));
    
// expect: 2294,2000,114422,97,98,99,97,121,49,NaN,TypeError,vo,98,2294,2000,114422,97,98,99,97,121,49,NaN,TypeError,vo,98,2294,2000,114422,97,98,99,97,121,49,NaN,TypeError,vo,98,patched1,98
