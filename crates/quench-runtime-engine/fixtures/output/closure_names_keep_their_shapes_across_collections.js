// forms: Specialized
// Closures of one site take their named shape from a memo, which collections that
// renumber shapes clear; names, descriptors and a later rename stay exact.

      const out = [];
      function make(i) {
        const named = () => i;
        const other = function inner() {};
        const method = { meth() {} }.meth;
        const anon = [() => 0][0];
        return [named, other, method, anon];
      }
      function churn() { let keep = null; for (let i = 0; i < 300000; i++) keep = { i, next: keep && i % 7 ? null : keep }; return keep; }
      for (let round = 0; round < 3; round++) {
        const fns = make(round);
        out.push(fns.map((f) => f.name).join("/"), Object.getOwnPropertyNames(fns[0]).join(), JSON.stringify(Object.getOwnPropertyDescriptor(fns[1], "name")));
        churn();
        const again = make(round + 10);
        out.push(again.map((f) => f.name).join("/"), again[0] !== fns[0]);
        Object.defineProperty(again[0], "name", { value: "renamed" });
        out.push(again[0].name, make(0)[0].name);
      }
      print(out.join("|"));
    
// expect: named/inner/meth/|length,name|{"value":"inner","writable":false,"enumerable":false,"configurable":true}|named/inner/meth/|true|renamed|named|named/inner/meth/|length,name|{"value":"inner","writable":false,"enumerable":false,"configurable":true}|named/inner/meth/|true|renamed|named|named/inner/meth/|length,name|{"value":"inner","writable":false,"enumerable":false,"configurable":true}|named/inner/meth/|true|renamed|named
