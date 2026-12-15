// forms: Specialized
// A direct eval's `var` may not redeclare its caller's lexical binding (ECMA-262
// EvalDeclarationInstantiation step 3), including a name a nested rest element binds.

      const out = [];
      let x = 1;
      try { eval("var [...x] = [2]"); out.push("none"); } catch (e) { out.push(e.name); }
      function g() { let y = 1; try { eval("var {...y} = {}"); out.push("none"); } catch (e) { out.push(e.name); } }
      g();
      function h() { eval("var [a, ...z] = [3, 4]"); return z[0]; }
      out.push(h(), x);
      print(out.join(" "));
    
// expect: SyntaxError SyntaxError 4 1
