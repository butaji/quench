// forms: Specialized
// A hoisted `var` whose `.length` is read before its assignment runs reads `undefined`
// (Node v22 oracle): the fused field read of a promoted local counts as a read, so the
// local's register starts `undefined`.

      function beforeDecl() { try { return b.length; } catch (e) { return e.constructor.name; } var b = arguments; }
      var out = [];
      for (var r = 0; r < 3; r++) out.push(String(beforeDecl(1, 2)));
      print(out.join(','));
    
// expect: TypeError,TypeError,TypeError
