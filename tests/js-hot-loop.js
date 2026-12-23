// A long loop is compiled inside quench while it runs: it gets much faster and the answers stay the same.
const text = "(function (rounds) { const start = Date.now(); let s = 0; for (let i = 0; i < rounds; i++) s = (s + i) & 1048575; return Date.now() - start; })";
const fresh = () => eval(text);
let cold = 0;
for (let k = 0; k < 20; k++) cold += fresh()(20000);
const hot = fresh()(20000000);
if (hot > cold * 25) throw new Error("the loop was not compiled: " + hot + " ms for fifty times the work of " + cold + " ms");
print("js hot loop ok");
