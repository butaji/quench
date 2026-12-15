// forms: Specialized, CompiledLanes
// The binding is materialized before the loop reads it: the object's own data answers.
(function(){
      function gather(first) {
        const all = arguments;
        let sum = 0;
        for (let i = 0; i < all.length; i = (i + 1) | 0) sum = (sum + all[i]) | 0;
        return (sum + first) | 0;
      }
      let t = 0;
      for (let calls = 0; calls < 3000; calls = (calls + 1) | 0) t = (t + gather(calls, 4, 5)) | 0;
      print(t);
})();
// expect: 9024000
