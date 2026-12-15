// forms: Specialized, CompiledLanes
// Chained sums of element reads keep raw double intermediates (`raw_results`), a NaN
// as the machine leaves it; what is stored, compared or used as a key is canonical: an
// integral sum is an int (=== and Map keys), a NaN is the one NaN (Map and Object.is).

      function run(x, out, n) {
        for (var i = 1; i < n - 3; i++) {
          var k = i - 1;
          out[i] = x[++k] + x[++k] + x[++k] + x[++k];
        }
      }
      var n = 64, x = [], out = [];
      for (var i = 0; i < n; i++) { x.push(i % 7 == 3 ? Infinity : i % 7 == 4 ? -Infinity : (i % 2 ? 0.5 : 1.5)); out.push(0); }
      for (var r = 0; r < 3000; r++) run(x, out, n);
      var keys = new Map(), ints = 0, nans = 0, same = 0;
      for (var i = 1; i < n - 3; i++) {
        var v = out[i];
        keys.set(v, 1);
        if (v === (v | 0)) ints++;
        if (v !== v) nans++;
        if (Object.is(v, NaN)) same++;
      }
      globalThis.answer = keys.size * 1000000 + ints * 10000 + nans * 100 + same;
print(globalThis.answer);
// expect: 4162727
