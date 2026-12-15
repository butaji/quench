// forms: Modes
      function bump(target, key) { target[key] += 1; return 0; }
      const poisoned = { toString() { throw new RangeError("no key"); } };
      let seen = "";
      for (let repeat = 0; repeat < 800; repeat++) {
        for (const key of ["a", 1]) bump({ a: 1, 1: 2 }, key);
        try { bump({}, poisoned); } catch (error) { seen = error.name + ":" + error.message; }
      }
      print(seen);
// expect: RangeError:no key
