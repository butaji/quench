// forms: Specialized, Compiled, CompiledLanes
// A lane body whose activation holds an environment runs it natively: its own locals
// (`LoadEnvLocal`/`StoreEnvLocal`) and the closure over them (`MakeClosure`), which
// materializes the environment the body then keeps reading and writing.
(function(){
      function counter(start) {
        let value = start;
        const bump = () => { value = value + 1; };
        const read = () => value;
        for (let i = 0; i < 200; i++) { bump(); value = value + 0; }
        return read() + value;
      }
      let total = 0;
      for (let calls = 0; calls < 3000; calls++) total = (total + counter(calls)) | 0;
      print(total);
})();
// expect: 10197000
