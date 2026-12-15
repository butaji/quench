// forms: Specialized
// Closures a lane makes promote their frame's environment once: siblings share it,
// later writes are seen, and per-iteration bindings stay distinct.

      const out = [];
      function counter() { let n = 0; const inc = () => ++n; const get = () => n; return [inc, get]; }
      function outer(a) { let b = a * 2; function mid(c) { const f = () => a + b + c; b++; return f; } return mid; }
      for (let i = 0; i < 3; i++) {
        const [inc, get] = counter(); inc(); inc(); out.push(get());
        const m = outer(i); const f1 = m(1); const f2 = m(10); out.push(f1(), f2(), f1.name, typeof f2);
        const fs = []; for (let j = 0; j < 3; j++) fs.push(() => j); out.push(fs.map(f => f()).join(''));
        const o = {}; out.push(Object.keys(o).length, Object.getPrototypeOf(o) === Object.prototype);
      }
      print(out.join(','));
    
// expect: 2,3,12,f,function,012,0,true,2,6,15,f,function,012,0,true,2,9,18,f,function,012,0,true
