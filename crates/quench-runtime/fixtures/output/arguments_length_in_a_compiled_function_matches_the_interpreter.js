// forms: Modes
      function count() { return arguments.length; }
      function forward() { return count.apply(null, arguments) + arguments.length; }
      let total = 0;
      for (let repeat = 0; repeat < 1000; repeat++) total += count(repeat, 1) + count() + count(1, 2, 3) + forward(1, 2);
      print(total);
// expect: 9000
