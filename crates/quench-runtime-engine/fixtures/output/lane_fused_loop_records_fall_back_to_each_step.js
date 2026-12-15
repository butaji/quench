// forms: Specialized

      function make() {
        let limit = 4;
        const seen = [];
        function count() { let n = 0; for (let i = 0; i < limit; i++) n += i; return n; }
        function countBig() { let n = 0n; for (let i = 0n; i < 3n; i++) n += i; return n; }
        function chain(a, b, c) { return (a + b) * c; }
        function square(a, b) { const t = a - b; return t * t; }
        function divide(a, b, c) { return a / b - c; }
        function store(x, i, v) { let last; for (let k = 0; k < 2; k++) last = x[i] = v + k; return last; }
        for (let round = 0; round < 3; round++) {
          seen.push(count());
          limit = round === 1 ? 'x' : 6;
          seen.push(String(countBig()));
          seen.push(chain(2, 3, 4), chain(2147483647, 1, 2), chain(0.5, 0.25, 4), chain('a', 1, 2), chain(1n, 2n, 3n));
          seen.push(square(3, 5), square(0.5, 2), 1 / square(-0, 0), chain(-0, -0, 1), divide(7, 2, 1), divide(1, 0, 1), String(divide(0, 0, 1)));
          const plain = [1, 2, 3];
          const holey = [1, , 3];
          const frozen = Object.freeze([1, 2, 3]);
          const typed = new Float64Array(3);
          seen.push(store(plain, 1, 10), plain.join('|'), store(holey, 1, 20), holey.join('|'), store(typed, 2, 0.5), typed.join('|'));
          const accessor = Object.defineProperty([0], 0, { set(v) { this.got = v; }, get() { return 'g'; } });
          seen.push(store(frozen, 0, 5), frozen.join('|'), store({}, 'k', 7), store(accessor, 0, 3), accessor.got, 1 / chain(-0, -0, 1));
        }
        return seen;
      }
      print(make().join(','));
    
// expect: 6,3,20,4294967296,3,NaN,9,4,2.25,Infinity,0,2.5,Infinity,NaN,11,1|11|3,21,1|21|3,1.5,0|0|1.5,6,1|2|3,8,4,4,-Infinity,15,3,20,4294967296,3,NaN,9,4,2.25,Infinity,0,2.5,Infinity,NaN,11,1|11|3,21,1|21|3,1.5,0|0|1.5,6,1|2|3,8,4,4,-Infinity,0,3,20,4294967296,3,NaN,9,4,2.25,Infinity,0,2.5,Infinity,NaN,11,1|11|3,21,1|21|3,1.5,0|0|1.5,6,1|2|3,8,4,4,-Infinity
