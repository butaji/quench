// forms: Modes
      function names(first, second) {
        written = (typeof missing === "undefined" ? 1 : 0) + arguments.length;
        const held = first + second;
        return () => held + written;
      }
      var written;
      let last = 0;
      for (let repeat = 0; repeat < 800; repeat++) last = names(repeat, 1, 2)();
      print(last);
      print(typeof written + typeof absent);
// expect: 804
// expect: numberundefined
