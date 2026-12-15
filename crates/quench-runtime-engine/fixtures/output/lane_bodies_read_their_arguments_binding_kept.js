// forms: Specialized, Compiled, CompiledLanes
// A lane body reads its own `arguments`: the count and the kept values a keeping activation
// holds. The values are the interpreter's.
(function(){
      function total(first) {
        let sum = 0;
        for (let i = 0; i < arguments.length; i = (i + 1) | 0) sum = (sum + arguments[i]) | 0;
        return (sum + first) | 0;
      }
      let t = 0;
      for (let calls = 0; calls < 3000; calls = (calls + 1) | 0) t = (t + total(calls, 1, 2, 3)) | 0;
      print(t);
})();
// expect: 9015000
