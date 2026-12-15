// forms: Specialized, Compiled, CompiledLanes
// A lane body answers natives that complete in place (`body_native_call_in_lane`) and stays
// native across them: a Math function, a string method and a Map read give the values the
// interpreter gives.
(function(){
      const seen = new Map([[1, 10], [2, 20]]);
      function mix(seed) {
        let bits = seed;
        for (let i = 0; i < 40; i++) bits = Math.imul(bits ^ (bits >>> 13), 0x85ebca6b) | 0;
        return bits + "abc".charCodeAt(seed & 1) + seen.get(1 + (seed & 1)) + Math.max(seed, 3);
      }
      let total = 0;
      for (let call = 0; call < 3000; call++) total = (total + mix(call)) | 0;
      print(total);
})();
// expect: 967757789
