// forms: Specialized
// Map and Set methods run in the lane; `get`/`has` look up in place. SameValueZero keys,
// subclasses, wrong receivers, mutation during a run and a replaced method stay exact.

      const out = [];
      const m = new Map([["a", 1], [NaN, "nan"], [0, "zero"], [{}, "obj"]]);
      const s = new Set(["x", -0, NaN]);
      const ws = new WeakSet(); const wm = new WeakMap(); const key = {}; ws.add(key); wm.set(key, 5);
      class M2 extends Map {}
      const m2 = new M2([["k", "v"]]);
      function run() {
        for (let i = 0; i < 3; i++) {
          out.push(m.get("a"), m.get(NaN), m.get(-0), m.get("missing"), m.get(), m.has("a"), m.has({}), s.has(0), s.has(NaN), s.has("y"), s.has());
          out.push(m2.get("k"), m2.has("k"), ws.has(key), wm.get(key));
          try { Map.prototype.get.call(s, "x"); } catch (e) { out.push(e.constructor.name); }
          try { Set.prototype.has.call(m, "a"); } catch (e) { out.push(e.constructor.name); }
          m.set("i" + i, i); out.push(m.get("i" + i), m.size); s.add(i); out.push(s.has(i), s.size);
          m.forEach((v, k) => { if (k === "a") out.push("fe" + v); });
          out.push([...m.keys()].length, [...s.values()].join("/"));
          m.delete("i" + i); s.delete(i);
        }
      }
      run();
      const saved = Map.prototype.get; Map.prototype.get = function (k) { return "patched:" + k; }; out.push(m.get("a")); Map.prototype.get = saved;
      print(out.join(","));
    
// expect: 1,nan,zero,,,true,false,true,true,false,false,v,true,true,5,TypeError,TypeError,0,5,true,3,fe1,5,x/0/NaN,1,nan,zero,,,true,false,false,true,false,false,v,true,true,5,TypeError,TypeError,1,5,true,3,fe1,5,x/NaN/1,1,nan,zero,,,true,false,false,true,false,false,v,true,true,5,TypeError,TypeError,2,5,true,3,fe1,5,x/NaN/2,patched:a
