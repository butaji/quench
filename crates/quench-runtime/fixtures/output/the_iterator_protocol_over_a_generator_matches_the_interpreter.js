// forms: Modes
      function* count(n) { try { for (let i = 0; i < n; i++) yield i; } finally { closed += 1; } }
      let closed = 0;
      function total(n) { let t = 0; for (const v of count(n)) t += v; return t; }
      function head(n) { const [first, second] = count(n); return first * 10 + second; }
      function spread(n) { return [...count(n), 100].length; }
      function keys(o) { let k = ""; for (const key in o) k += key; return k; }
      let answer = "";
      for (let repeat = 0; repeat < 600; repeat++) {
        answer = total(6) + "," + head(5) + "," + spread(4) + "," + keys({ x: 1, y: 2, 3: 3 });
      }
      print(answer);
      print(closed);
// expect: 15,1,5,3xy
// expect: 1800
