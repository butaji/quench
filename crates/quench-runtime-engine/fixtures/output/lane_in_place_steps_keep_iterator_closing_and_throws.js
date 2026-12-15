// forms: Specialized

      const out = [];
      function userIter(n, log, opts = {}) {
        return { [Symbol.iterator]() { let i = 0; return { next() { if (opts.badResult && i === 1) return 5; if (opts.throwAt === i) throw new Error("next" + i); return { value: i, done: i++ >= n }; }, return() { log.push("ret"); return {}; } }; } };
      }
      function run(k) {
        const log = [];
        for (const v of [1, 2, 3]) { if (v === 2) break; log.push(v); }
        for (const v of userIter(3, log)) { if (v === 1) break; log.push("u" + v); }
        try { for (const v of userIter(3, log)) { if (v === 1) throw new Error("x"); } } catch (e) { log.push(e.message); }
        try { for (const v of userIter(3, log, { throwAt: 1 })) log.push("t" + v); } catch (e) { log.push(e.message); }
        try { for (const v of userIter(3, log, { badResult: true })) log.push("b" + v); } catch (e) { log.push(e.constructor.name); }
        const f = () => { for (const v of userIter(5, log)) { if (v === 2) return v; } };
        log.push(f());
        const [a, b, ...rest] = userIter(4, log); log.push(a, b, rest.join("+"));
        const [x] = userIter(4, log); log.push(x);
        log.push([...new Set([3, 1, 3])].join(), [..."héllo"].length, Array.from(new Map([[1, 2]])).join());
        function* gen() { try { yield 1; yield 2; } finally { log.push("fin"); } }
        for (const g of gen()) { log.push("g" + g); break; }
        try { for (const z of 5) {} } catch (e) { log.push(e.constructor.name); }
        class C { #p = k; static sum(list) { let s = 0; for (const c of list) s += #p in c ? c.#p : 0; return s; } }
        log.push(C.sum([new C(), {}, new C()]));
        out.push(log.join(","));
      }
      for (let k = 0; k < 3; k++) run(k);
      print(out.join("|"));
    
// expect: 1,u0,ret,ret,x,t0,next1,b0,TypeError,ret,2,0,1,2+3,ret,0,3,1,5,1,2,g1,fin,TypeError,0|1,u0,ret,ret,x,t0,next1,b0,TypeError,ret,2,0,1,2+3,ret,0,3,1,5,1,2,g1,fin,TypeError,2|1,u0,ret,ret,x,t0,next1,b0,TypeError,ret,2,0,1,2+3,ret,0,3,1,5,1,2,g1,fin,TypeError,4
